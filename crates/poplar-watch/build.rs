use std::error::Error;
use std::path::{Path, PathBuf};

#[expect(
    unreachable_pub,
    reason = "the module is the library's public API; a build script has nothing to export"
)]
#[path = "../poplar-core/src/product.rs"]
mod product;

use product::DISPLAY_NAME;

const ICON_FILE: &str = "../../assets/icon/app.ico";

const APP_ICON: u16 = 1;

const RT_ICON: u16 = 3;
const RT_GROUP_ICON: u16 = 14;
const RT_VERSION: u16 = 16;

const VERSION_INFO: u16 = 1;

const STRING_TABLE: &str = "040904B0";
const TRANSLATION: u32 = 0x04B0_0409;

const VS_FFI_SIGNATURE: u32 = 0xFEEF_04BD;
const VS_FFI_STRUCVERSION: u32 = 0x0001_0000;
const VS_FFI_FILEFLAGSMASK: u32 = 0x3F;
const VOS_NT_WINDOWS32: u32 = 0x0004_0004;
const VFT_APP: u32 = 1;

const BINARY_VALUE: u16 = 0;
const TEXT_VALUE: u16 = 1;

const LANGUAGE: u32 = 0;

const SUBDIRECTORY: u32 = 0x8000_0000;

const ICON_FILE_HEADER: usize = 6;
const ICON_FILE_ENTRY: usize = 16;
const RESOURCE_DIRECTORY: usize = 16;
const RESOURCE_DIRECTORY_ENTRY: usize = 8;
const RESOURCE_DATA_ENTRY: usize = 16;
const COFF_HEADER: usize = 20;
const SECTION_HEADER: usize = 40;
const RELOCATION: usize = 10;

const IMAGE_SCN_CNT_INITIALIZED_DATA: u32 = 0x0000_0040;
const IMAGE_SCN_ALIGN_4BYTES: u32 = 0x0030_0000;
const IMAGE_SCN_MEM_READ: u32 = 0x4000_0000;

const IMAGE_SYM_CLASS_STATIC: u8 = 3;

fn main() -> Result<(), Box<dyn Error>> {
    directive("cargo:rerun-if-changed=build.rs");
    directive("cargo:rerun-if-changed=../poplar-core/src/product.rs");
    directive(&format!("cargo:rerun-if-changed={ICON_FILE}"));

    let out_dir = PathBuf::from(std::env::var_os("OUT_DIR").ok_or("OUT_DIR is not set")?);
    let arch = std::env::var("CARGO_CFG_TARGET_ARCH")?;
    let machine = Machine::for_arch(&arch).ok_or_else(|| format!("no COFF machine for {arch}"))?;

    let mut resources = icon_resources(APP_ICON, Path::new(ICON_FILE))?;

    resources.push(Resource {
        kind: RT_VERSION,
        id: VERSION_INFO,
        data: version_info()?,
    });

    resources.sort_by_key(|resource| (resource.kind, resource.id));

    let object = coff_object(machine, &resources)?;
    let object_path = out_dir.join("poplar-watch-resources.o");
    std::fs::write(&object_path, object)?;

    directive(&format!(
        "cargo:rustc-link-arg-bins={}",
        object_path.display()
    ));

    Ok(())
}

fn directive(line: &str) {
    println!("{line}");
}

#[derive(Debug, Clone, Copy)]
struct Machine {
    id: u16,
    image_relative_reloc: u16,
}

impl Machine {
    fn for_arch(arch: &str) -> Option<Self> {
        let (id, image_relative_reloc) = match arch {
            "x86_64" => (0x8664, 0x0003),
            "x86" => (0x014C, 0x0007),
            "aarch64" => (0xAA64, 0x0002),
            _ => return None,
        };

        Some(Self {
            id,
            image_relative_reloc,
        })
    }
}

#[derive(Debug)]
struct Resource {
    kind: u16,
    id: u16,
    data: Vec<u8>,
}

#[derive(Debug)]
struct IconImage {
    description: [u8; 12],
    data: Vec<u8>,
}

fn icon_resources(group_id: u16, path: &Path) -> Result<Vec<Resource>, Box<dyn Error>> {
    let images = read_icon_file(path)?;

    let mut directory = Vec::new();
    put_u16(&mut directory, 0);
    put_u16(&mut directory, 1);
    put_u16(&mut directory, u16::try_from(images.len())?);

    let mut resources = Vec::new();

    for (image, id) in images.into_iter().zip(1_u16..) {
        directory.extend_from_slice(&image.description);
        put_u16(&mut directory, id);

        resources.push(Resource {
            kind: RT_ICON,
            id,
            data: image.data,
        });
    }

    resources.push(Resource {
        kind: RT_GROUP_ICON,
        id: group_id,
        data: directory,
    });

    Ok(resources)
}

fn version_info() -> Result<Vec<u8>, Box<dyn Error>> {
    let part = |name: &str| -> Result<u32, Box<dyn Error>> {
        Ok(u32::from(std::env::var(name)?.parse::<u16>()?))
    };

    let major = part("CARGO_PKG_VERSION_MAJOR")?;
    let minor = part("CARGO_PKG_VERSION_MINOR")?;
    let patch = part("CARGO_PKG_VERSION_PATCH")?;
    let version = std::env::var("CARGO_PKG_VERSION")?;

    let mut fixed = Vec::new();

    for field in [
        VS_FFI_SIGNATURE,
        VS_FFI_STRUCVERSION,
        major << 16 | minor,
        patch << 16,
        major << 16 | minor,
        patch << 16,
        VS_FFI_FILEFLAGSMASK,
        0,
        VOS_NT_WINDOWS32,
        VFT_APP,
        0,
        0,
        0,
    ] {
        put_u32(&mut fixed, field);
    }

    let strings = [
        ("FileDescription", DISPLAY_NAME),
        ("FileVersion", &version),
        ("OriginalFilename", "PoplarWatch.exe"),
        ("ProductName", DISPLAY_NAME),
        ("ProductVersion", &version),
    ]
    .into_iter()
    .map(|(key, value)| text_node(key, value))
    .collect::<Result<Vec<_>, _>>()?;

    let table = version_node(STRING_TABLE, TEXT_VALUE, &[], 0, &strings)?;
    let string_file_info = version_node("StringFileInfo", TEXT_VALUE, &[], 0, &[table])?;

    let translation = version_node(
        "Translation",
        BINARY_VALUE,
        &TRANSLATION.to_le_bytes(),
        4,
        &[],
    )?;
    let var_file_info = version_node("VarFileInfo", TEXT_VALUE, &[], 0, &[translation])?;

    version_node(
        "VS_VERSION_INFO",
        BINARY_VALUE,
        &fixed,
        fixed.len(),
        &[string_file_info, var_file_info],
    )
}

fn text_node(key: &str, value: &str) -> Result<Vec<u8>, Box<dyn Error>> {
    let units: Vec<u16> = value.encode_utf16().chain([0]).collect();
    let bytes: Vec<u8> = units.iter().flat_map(|unit| unit.to_le_bytes()).collect();

    version_node(key, TEXT_VALUE, &bytes, units.len(), &[])
}

fn version_node(
    key: &str,
    kind: u16,
    value: &[u8],
    value_len: usize,
    children: &[Vec<u8>],
) -> Result<Vec<u8>, Box<dyn Error>> {
    let mut node = Vec::new();
    put_u16(&mut node, 0);
    put_u16(&mut node, u16::try_from(value_len)?);
    put_u16(&mut node, kind);

    for unit in key.encode_utf16().chain([0]) {
        put_u16(&mut node, unit);
    }

    node.resize(node.len().next_multiple_of(4), 0);
    node.extend_from_slice(value);

    for child in children {
        node.resize(node.len().next_multiple_of(4), 0);
        node.extend_from_slice(child);
    }

    let len = u16::try_from(node.len())?.to_le_bytes();
    node[..2].copy_from_slice(&len);

    Ok(node)
}

fn read_icon_file(path: &Path) -> Result<Vec<IconImage>, Box<dyn Error>> {
    let file = std::fs::read(path)?;
    let not_an_icon = || format!("{} is not an icon file", path.display());

    let header = file.get(..ICON_FILE_HEADER).ok_or_else(not_an_icon)?;

    if header[..4] != [0, 0, 1, 0] {
        return Err(not_an_icon().into());
    }

    let count = usize::from(u16::from_le_bytes([header[4], header[5]]));

    (0..count)
        .map(|index| {
            let start = ICON_FILE_HEADER + index * ICON_FILE_ENTRY;
            let entry = file
                .get(start..start + ICON_FILE_ENTRY)
                .ok_or_else(not_an_icon)?;

            let size = usize::try_from(u32::from_le_bytes(entry[8..12].try_into()?))?;
            let offset = usize::try_from(u32::from_le_bytes(entry[12..16].try_into()?))?;
            let data = file.get(offset..offset + size).ok_or_else(not_an_icon)?;

            Ok(IconImage {
                description: entry[..12].try_into()?,
                data: data.to_vec(),
            })
        })
        .collect()
}

fn coff_object(machine: Machine, resources: &[Resource]) -> Result<Vec<u8>, Box<dyn Error>> {
    let section = ResourceSection::new(resources)?;

    let raw_data_at = COFF_HEADER + SECTION_HEADER;
    let relocations_at = raw_data_at + section.bytes.len();
    let symbols_at = relocations_at + section.relocations.len() * RELOCATION;

    let mut object = Vec::new();

    put_u16(&mut object, machine.id);
    put_u16(&mut object, 1);
    put_u32(&mut object, 0);
    put_u32(&mut object, u32::try_from(symbols_at)?);
    put_u32(&mut object, 1);
    put_u16(&mut object, 0);
    put_u16(&mut object, 0);

    object.extend_from_slice(b".rsrc\0\0\0");
    put_u32(&mut object, 0);
    put_u32(&mut object, 0);
    put_u32(&mut object, u32::try_from(section.bytes.len())?);
    put_u32(&mut object, u32::try_from(raw_data_at)?);
    put_u32(&mut object, u32::try_from(relocations_at)?);
    put_u32(&mut object, 0);
    put_u16(&mut object, u16::try_from(section.relocations.len())?);
    put_u16(&mut object, 0);
    put_u32(
        &mut object,
        IMAGE_SCN_CNT_INITIALIZED_DATA | IMAGE_SCN_ALIGN_4BYTES | IMAGE_SCN_MEM_READ,
    );

    object.extend_from_slice(&section.bytes);

    for &at in &section.relocations {
        put_u32(&mut object, at);
        put_u32(&mut object, 0);
        put_u16(&mut object, machine.image_relative_reloc);
    }

    object.extend_from_slice(b".rsrc\0\0\0");
    put_u32(&mut object, 0);
    put_u16(&mut object, 1);
    put_u16(&mut object, 0);
    object.push(IMAGE_SYM_CLASS_STATIC);
    object.push(0);

    put_u32(&mut object, 4);

    Ok(object)
}

struct ResourceSection {
    bytes: Vec<u8>,
    relocations: Vec<u32>,
}

impl ResourceSection {
    fn new(resources: &[Resource]) -> Result<Self, Box<dyn Error>> {
        let types: Vec<&[Resource]> = resources
            .chunk_by(|left, right| left.kind == right.kind)
            .collect();

        let type_directories_at = directory_len(types.len());
        let language_directories_at = type_directories_at
            + types
                .iter()
                .map(|resources| directory_len(resources.len()))
                .sum::<usize>();
        let language_directory_len = directory_len(1);
        let data_entries_at = language_directories_at + resources.len() * language_directory_len;
        let data_at = (data_entries_at + resources.len() * RESOURCE_DATA_ENTRY).next_multiple_of(8);

        let mut bytes = Vec::new();
        put_directory(&mut bytes, types.len())?;

        let mut type_directory_at = type_directories_at;

        for resources in &types {
            put_u32(&mut bytes, u32::from(resources[0].kind));
            put_u32(&mut bytes, SUBDIRECTORY | u32::try_from(type_directory_at)?);
            type_directory_at += directory_len(resources.len());
        }

        let mut language_directory_at = language_directories_at;

        for resources in &types {
            put_directory(&mut bytes, resources.len())?;

            for resource in *resources {
                put_u32(&mut bytes, u32::from(resource.id));
                put_u32(
                    &mut bytes,
                    SUBDIRECTORY | u32::try_from(language_directory_at)?,
                );
                language_directory_at += language_directory_len;
            }
        }

        for index in 0..resources.len() {
            put_directory(&mut bytes, 1)?;
            put_u32(&mut bytes, LANGUAGE);
            put_u32(
                &mut bytes,
                u32::try_from(data_entries_at + index * RESOURCE_DATA_ENTRY)?,
            );
        }

        let mut relocations = Vec::with_capacity(resources.len());
        let mut resource_at = data_at;

        for resource in resources {
            relocations.push(u32::try_from(bytes.len())?);
            put_u32(&mut bytes, u32::try_from(resource_at)?);
            put_u32(&mut bytes, u32::try_from(resource.data.len())?);
            put_u32(&mut bytes, 0);
            put_u32(&mut bytes, 0);
            resource_at += resource.data.len().next_multiple_of(8);
        }

        for resource in resources {
            bytes.resize(bytes.len().next_multiple_of(8), 0);
            bytes.extend_from_slice(&resource.data);
        }

        Ok(Self { bytes, relocations })
    }
}

fn directory_len(entries: usize) -> usize {
    RESOURCE_DIRECTORY + entries * RESOURCE_DIRECTORY_ENTRY
}

fn put_directory(out: &mut Vec<u8>, id_entries: usize) -> Result<(), Box<dyn Error>> {
    put_u32(out, 0);
    put_u32(out, 0);
    put_u16(out, 0);
    put_u16(out, 0);
    put_u16(out, 0);
    put_u16(out, u16::try_from(id_entries)?);

    Ok(())
}

fn put_u16(out: &mut Vec<u8>, value: u16) {
    out.extend_from_slice(&value.to_le_bytes());
}

fn put_u32(out: &mut Vec<u8>, value: u32) {
    out.extend_from_slice(&value.to_le_bytes());
}
