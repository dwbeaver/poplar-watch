//! Links `assets/icon/app.ico` and `assets/icon/tray.ico` into the executable as icon
//! resources: Explorer shows the first as the file icon, and the tray loads the second
//! straight from the image, with nothing decoded or copied at run time. Also links a version
//! resource, whose description Task Manager and the startup apps list show as the name.
//!
//! The resources go into a COFF object with a `.rsrc` section, the form `windres` and
//! `cvtres` produce, so no resource compiler is needed. The linker takes it like any other
//! object. Also writes `resource.rs`, which `src/resource.rs` includes, with the tray icon's id.
//!
//! The tray icon's images are stored as plain bitmaps rather than the PNGs in the file:
//! user32 decodes PNG icon images through WIC, which loads `WindowsCodecs.dll` and
//! `IconCodecService.dll` into the process and measured about 64 KB more private memory.

#![expect(
    clippy::cargo_common_metadata,
    reason = "the project has no public repository yet, and a made-up URL would be worse"
)]

use std::error::Error;
use std::path::{Path, PathBuf};

#[expect(
    unreachable_pub,
    reason = "the module is the library's public API; a build script has nothing to export"
)]
#[path = "../poplar-core/src/product.rs"]
mod product;

use product::DISPLAY_NAME;

/// The icon files, relative to this crate's directory, where Cargo runs build scripts.
const ICON_DIR: &str = "../../assets/icon";

/// Icon group ids. Explorer shows the group with the lowest id as the file icon, so the app
/// icon must stay below every other group.
const APP_ICON: u16 = 1;
const TRAY_ICON: u16 = 2;

/// Resource type ids from `winuser.h`.
const RT_ICON: u16 = 3;
const RT_GROUP_ICON: u16 = 14;
const RT_VERSION: u16 = 16;

/// `VS_VERSION_INFO`, the only id a version resource has.
const VERSION_INFO: u16 = 1;

/// String table key and translation for US English text in UTF-16 (code page 1200). Windows
/// falls back to this table whatever the UI language.
const STRING_TABLE: &str = "040904B0";
const TRANSLATION: u32 = 0x04B0_0409;

/// `VS_FIXEDFILEINFO` fields: its signature and structure version, every defined flag
/// bit, a Win32 program on Windows NT, and an application.
const VS_FFI_SIGNATURE: u32 = 0xFEEF_04BD;
const VS_FFI_STRUCVERSION: u32 = 0x0001_0000;
const VS_FFI_FILEFLAGSMASK: u32 = 0x3F;
const VOS_NT_WINDOWS32: u32 = 0x0004_0004;
const VFT_APP: u32 = 1;

/// `wType` of a version node: binary or text value.
const BINARY_VALUE: u16 = 0;
const TEXT_VALUE: u16 = 1;

/// `LANG_NEUTRAL`: `FindResource` tries the neutral language first, whatever the UI language.
const LANGUAGE: u32 = 0;

/// Subdirectory flag in a resource directory entry's offset.
const SUBDIRECTORY: u32 = 0x8000_0000;

/// Sizes of the fixed records, in bytes.
const ICON_FILE_HEADER: usize = 6;
const ICON_FILE_ENTRY: usize = 16;
const RESOURCE_DIRECTORY: usize = 16;
const RESOURCE_DIRECTORY_ENTRY: usize = 8;
const RESOURCE_DATA_ENTRY: usize = 16;
const COFF_HEADER: usize = 20;
const SECTION_HEADER: usize = 40;
const RELOCATION: usize = 10;

/// `.rsrc` holds initialised, read-only data aligned to 4 bytes.
const IMAGE_SCN_CNT_INITIALIZED_DATA: u32 = 0x0000_0040;
const IMAGE_SCN_ALIGN_4BYTES: u32 = 0x0030_0000;
const IMAGE_SCN_MEM_READ: u32 = 0x4000_0000;

/// `IMAGE_SYM_CLASS_STATIC`: the section symbol the relocations refer to.
const IMAGE_SYM_CLASS_STATIC: u8 = 3;

/// Largest tray image kept, in pixels: the small-icon size at 400% scaling. Above that,
/// `LoadImageW` scales this one up, which beats carrying a 256 KB bitmap nobody asks for.
const LARGEST_TRAY_IMAGE: u8 = 64;

const PNG_SIGNATURE: &[u8] = b"\x89PNG\r\n\x1a\n";

/// Size of the `BITMAPINFOHEADER` that starts a bitmap icon image.
const BITMAP_INFO_HEADER: u32 = 40;

fn main() -> Result<(), Box<dyn Error>> {
    directive("cargo:rerun-if-changed=build.rs");
    directive("cargo:rerun-if-changed=../poplar-core/src/product.rs");
    directive(&format!("cargo:rerun-if-changed={ICON_DIR}"));

    let out_dir = PathBuf::from(std::env::var_os("OUT_DIR").ok_or("OUT_DIR is not set")?);
    let arch = std::env::var("CARGO_CFG_TARGET_ARCH")?;
    let machine = Machine::for_arch(&arch).ok_or_else(|| format!("no COFF machine for {arch}"))?;

    let mut resources = icon_resources(&[
        (APP_ICON, "app.ico", Storage::AsIs),
        (TRAY_ICON, "tray.ico", Storage::Bitmaps),
    ])?;

    resources.push(Resource {
        kind: RT_VERSION,
        id: VERSION_INFO,
        data: version_info()?,
    });

    // The resource directory lists types and ids in ascending order.
    resources.sort_by_key(|resource| (resource.kind, resource.id));

    let object = coff_object(machine, &resources)?;
    let object_path = out_dir.join("poplar-watch-resources.o");
    std::fs::write(&object_path, object)?;

    // Only the executable carries the resources; test harnesses have no use for them.
    directive(&format!(
        "cargo:rustc-link-arg-bins={}",
        object_path.display()
    ));

    let code = format!(
        "// Generated by build.rs. Do not edit.\n\n\
         /// Id of the notification-area icon group in this executable's resources.\n\
         pub(crate) const TRAY_ICON: u16 = {TRAY_ICON};\n"
    );
    std::fs::write(out_dir.join("resource.rs"), code)?;

    Ok(())
}

/// Cargo reads build script directives from standard output.
fn directive(line: &str) {
    println!("{line}");
}

/// The target's COFF machine type and the relocation that stores an image-relative address.
#[derive(Debug, Clone, Copy)]
struct Machine {
    id: u16,
    image_relative_reloc: u16,
}

impl Machine {
    fn for_arch(arch: &str) -> Option<Self> {
        let (id, image_relative_reloc) = match arch {
            // IMAGE_FILE_MACHINE_AMD64, IMAGE_REL_AMD64_ADDR32NB
            "x86_64" => (0x8664, 0x0003),
            // IMAGE_FILE_MACHINE_I386, IMAGE_REL_I386_DIR32NB
            "x86" => (0x014C, 0x0007),
            // IMAGE_FILE_MACHINE_ARM64, IMAGE_REL_ARM64_ADDR32NB
            "aarch64" => (0xAA64, 0x0002),
            _ => return None,
        };

        Some(Self {
            id,
            image_relative_reloc,
        })
    }
}

/// One resource: its type, its id and its bytes.
#[derive(Debug)]
struct Resource {
    kind: u16,
    id: u16,
    data: Vec<u8>,
}

/// One image of an `.ico` file.
#[derive(Debug)]
struct IconImage {
    /// Width, height, colour count, reserved, planes, bit count and byte size: the part of
    /// the file's directory entry that the resource's group directory repeats as is.
    description: [u8; 12],
    data: Vec<u8>,
}

/// How an icon file's images are stored in the executable.
#[derive(Debug, Clone, Copy)]
enum Storage {
    /// As in the file. For an icon only Explorer reads, where PNG keeps the executable small.
    AsIs,
    /// As 32-bit bitmaps no larger than `LARGEST_TRAY_IMAGE`, for an icon this process
    /// loads itself; see the module documentation.
    Bitmaps,
}

/// Every image of each icon file as an `RT_ICON`, plus one `RT_GROUP_ICON` per file under
/// the given id.
fn icon_resources(groups: &[(u16, &str, Storage)]) -> Result<Vec<Resource>, Box<dyn Error>> {
    let mut resources = Vec::new();
    let mut next_image_id: u16 = 1;

    for &(group_id, file, storage) in groups {
        let images = read_icon_file(&Path::new(ICON_DIR).join(file))?;

        let images = match storage {
            Storage::AsIs => images,
            Storage::Bitmaps => as_bitmaps(images)?,
        };

        let mut directory = Vec::new();
        put_u16(&mut directory, 0);
        put_u16(&mut directory, 1);
        put_u16(&mut directory, u16::try_from(images.len())?);

        for image in images {
            directory.extend_from_slice(&image.description);
            put_u16(&mut directory, next_image_id);

            resources.push(Resource {
                kind: RT_ICON,
                id: next_image_id,
                data: image.data,
            });

            next_image_id = next_image_id.checked_add(1).ok_or("too many icon images")?;
        }

        resources.push(Resource {
            kind: RT_GROUP_ICON,
            id: group_id,
            data: directory,
        });
    }

    Ok(resources)
}

/// The `VS_VERSIONINFO` resource: the package version, and the display name as both file
/// description and product name.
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
        ("OriginalFilename", "poplar-watch.exe"),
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

/// A `String` node: a key and a NUL-terminated UTF-16 value, its length counted in units.
fn text_node(key: &str, value: &str) -> Result<Vec<u8>, Box<dyn Error>> {
    let units: Vec<u16> = value.encode_utf16().chain([0]).collect();
    let bytes: Vec<u8> = units.iter().flat_map(|unit| unit.to_le_bytes()).collect();

    version_node(key, TEXT_VALUE, &bytes, units.len(), &[])
}

/// One node of a version resource: length, value length, type, NUL-terminated UTF-16 key,
/// then the value and the children, each starting on a 4-byte boundary.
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

/// Keeps the images up to `LARGEST_TRAY_IMAGE` and turns the PNG ones into bitmaps.
fn as_bitmaps(images: Vec<IconImage>) -> Result<Vec<IconImage>, Box<dyn Error>> {
    images
        .into_iter()
        // A width byte of 0 means 256.
        .filter(|image| (1..=LARGEST_TRAY_IMAGE).contains(&image.description[0]))
        .map(|image| {
            if image.data.starts_with(PNG_SIGNATURE) {
                bitmap_from_png(&image.data)
            } else {
                Ok(image)
            }
        })
        .collect()
}

/// A PNG icon image as the classic icon bitmap: a `BITMAPINFOHEADER` of twice the height,
/// bottom-up 32-bit BGRA pixels with straight alpha, then a 1-bit mask that is set where
/// the pixel is fully transparent.
fn bitmap_from_png(png_bytes: &[u8]) -> Result<IconImage, Box<dyn Error>> {
    let mut decoder = png::Decoder::new(std::io::Cursor::new(png_bytes));
    decoder.set_transformations(png::Transformations::normalize_to_color8());

    let mut reader = decoder.read_info()?;
    let mut buffer = vec![0; reader.output_buffer_size().ok_or("PNG too large")?];
    let frame = reader.next_frame(&mut buffer)?;

    if frame.color_type != png::ColorType::Rgba {
        return Err(format!("icon PNG is {:?}, expected RGBA", frame.color_type).into());
    }

    let side = u8::try_from(frame.width)?;

    if frame.height != frame.width {
        return Err("icon PNG is not square".into());
    }

    let width = usize::from(side);
    let mask_row_len = width.div_ceil(32) * 4;
    let rows: Vec<&[u8]> = buffer
        .chunks_exact(frame.line_size)
        .take(width)
        .rev()
        .collect();

    let mut data = Vec::new();
    put_u32(&mut data, BITMAP_INFO_HEADER);
    put_u32(&mut data, frame.width);
    put_u32(&mut data, frame.height * 2);
    put_u16(&mut data, 1);
    put_u16(&mut data, 32);
    data.resize(usize::try_from(BITMAP_INFO_HEADER)?, 0);

    for row in &rows {
        for &[red, green, blue, alpha] in row.as_chunks::<4>().0 {
            data.extend_from_slice(&[blue, green, red, alpha]);
        }
    }

    for row in &rows {
        let mut mask = vec![0; mask_row_len];

        for (x, &[_, _, _, alpha]) in row.as_chunks::<4>().0.iter().enumerate() {
            if alpha == 0 {
                mask[x / 8] |= 0x80 >> (x % 8);
            }
        }

        data.extend_from_slice(&mask);
    }

    // Width, height, no palette, reserved, one plane, 32 bits, byte size.
    let mut description = [side, side, 0, 0, 1, 0, 32, 0, 0, 0, 0, 0];
    description[8..].copy_from_slice(&u32::try_from(data.len())?.to_le_bytes());

    Ok(IconImage { description, data })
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

/// A COFF object with one `.rsrc` section holding `resources`, which must be sorted by type
/// and id.
fn coff_object(machine: Machine, resources: &[Resource]) -> Result<Vec<u8>, Box<dyn Error>> {
    let section = ResourceSection::new(resources)?;

    let raw_data_at = COFF_HEADER + SECTION_HEADER;
    let relocations_at = raw_data_at + section.bytes.len();
    let symbols_at = relocations_at + section.relocations.len() * RELOCATION;

    let mut object = Vec::new();

    // File header: one section, one symbol, no optional header.
    put_u16(&mut object, machine.id);
    put_u16(&mut object, 1);
    put_u32(&mut object, 0);
    put_u32(&mut object, u32::try_from(symbols_at)?);
    put_u32(&mut object, 1);
    put_u16(&mut object, 0);
    put_u16(&mut object, 0);

    // Section header.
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

    // Each data entry's offset holds its position in the section; the relocation against
    // the section symbol turns it into an address relative to the image base.
    for &at in &section.relocations {
        put_u32(&mut object, at);
        put_u32(&mut object, 0);
        put_u16(&mut object, machine.image_relative_reloc);
    }

    // Symbol 0: the section itself.
    object.extend_from_slice(b".rsrc\0\0\0");
    put_u32(&mut object, 0);
    put_u16(&mut object, 1);
    put_u16(&mut object, 0);
    object.push(IMAGE_SYM_CLASS_STATIC);
    object.push(0);

    // An empty string table is just its own 4-byte length.
    put_u32(&mut object, 4);

    Ok(object)
}

/// The bytes of a `.rsrc` section: a three-level directory (type, id, language), one data
/// entry per resource, then the resource bytes.
struct ResourceSection {
    bytes: Vec<u8>,
    /// Offsets of the fields that hold section offsets and need relocating.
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

/// A resource directory header with `id_entries` entries, all named by id.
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
