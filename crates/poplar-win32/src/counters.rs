//! Reads the raw system counters the metrics are computed from. All of them are cheap
//! user-mode calls that need no elevation: no WMI, no PDH, no driver.

use std::ptr::{self, NonNull};

use windows::Win32::Foundation::{FILETIME, NO_ERROR};
use windows::Win32::NetworkManagement::IpHelper::{
    FreeMibTable, GetIfTable2, MIB_IF_ROW2, MIB_IF_TABLE2,
};
use windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;
use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows::Win32::System::Threading::GetSystemTimes;

use crate::{os, struct_size, Error};
use poplar_core::metrics::cpu::CpuTimes;
use poplar_core::metrics::memory::MemoryStatus;
use poplar_core::metrics::network::NetTotals;
use poplar_core::metrics::Reading;

/// `IF_TYPE_SOFTWARE_LOOPBACK` from `ipifcons.h`.
const IF_TYPE_SOFTWARE_LOOPBACK: u32 = 24;

/// Bits of `InterfaceAndOperStatusFlags`: a physical adapter, and a filter driver layered on
/// one. Filters mirror their adapter's traffic and would count it twice.
const HARDWARE_INTERFACE: u8 = 0b01;
const FILTER_INTERFACE: u8 = 0b10;

/// Reads every counter at once.
///
/// # Errors
///
/// Returns the [`Error`] of the Win32 call that failed.
pub fn read() -> Result<Reading, Error> {
    Ok(Reading {
        cpu: cpu_times()?,
        memory: memory_status()?,
        network: network_totals(),
    })
}

fn cpu_times() -> Result<CpuTimes, Error> {
    let mut idle = FILETIME::default();
    let mut kernel = FILETIME::default();
    let mut user = FILETIME::default();

    // SAFETY: the three out pointers refer to locals.
    unsafe {
        GetSystemTimes(
            Some(&raw mut idle),
            Some(&raw mut kernel),
            Some(&raw mut user),
        )
    }
    .map_err(os("GetSystemTimes"))?;

    Ok(CpuTimes {
        idle: ticks(idle),
        kernel: ticks(kernel),
        user: ticks(user),
    })
}

fn ticks(time: FILETIME) -> u64 {
    u64::from(time.dwHighDateTime) << 32 | u64::from(time.dwLowDateTime)
}

fn memory_status() -> Result<MemoryStatus, Error> {
    let mut status = MEMORYSTATUSEX {
        dwLength: struct_size::<MEMORYSTATUSEX>(),
        ..Default::default()
    };

    // SAFETY: `status` is a local with its length field set, as the call requires.
    unsafe { GlobalMemoryStatusEx(&raw mut status) }.map_err(os("GlobalMemoryStatusEx"))?;

    Ok(MemoryStatus {
        total_bytes: status.ullTotalPhys,
        available_bytes: status.ullAvailPhys,
    })
}

/// `None` when the interface table cannot be read; the HUD then shows no traffic.
fn network_totals() -> Option<NetTotals> {
    let table = InterfaceTable::read()?;

    let mut totals = NetTotals {
        received: 0,
        sent: 0,
    };

    for row in table.rows() {
        let flags = row.InterfaceAndOperStatusFlags._bitfield;
        let counted = row.Type != IF_TYPE_SOFTWARE_LOOPBACK
            && row.OperStatus == IfOperStatusUp
            && flags & HARDWARE_INTERFACE != 0
            && flags & FILTER_INTERFACE == 0;

        if counted {
            totals.received += row.InOctets;
            totals.sent += row.OutOctets;
        }
    }

    Some(totals)
}

/// The interface table `GetIfTable2` allocates, freed on drop.
struct InterfaceTable(NonNull<MIB_IF_TABLE2>);

impl InterfaceTable {
    fn read() -> Option<Self> {
        let mut table = ptr::null_mut();

        // SAFETY: `table` is a valid out pointer; on success it receives a table this value
        // then owns.
        let status = unsafe { GetIfTable2(&raw mut table) };

        if status != NO_ERROR {
            return None;
        }

        NonNull::new(table).map(Self)
    }

    fn rows(&self) -> &[MIB_IF_ROW2] {
        let table = self.0.as_ptr();

        // SAFETY: the table is alive while `self` is and GetIfTable2 initialised it.
        let count = unsafe { (*table).NumEntries };
        let count = usize::try_from(count).unwrap_or(0);

        // `Table` is declared with one element but is variable-length. The pointer is taken
        // from the allocation itself, not from a reference to that one-element array, so it
        // may cover every row.
        // SAFETY: a field projection on the live allocation; no reference is created.
        let first = unsafe { ptr::addr_of!((*table).Table) }.cast::<MIB_IF_ROW2>();

        // SAFETY: the allocation holds `NumEntries` initialised rows starting at `first`, and
        // they stay alive and unmodified while `self` is borrowed.
        unsafe { std::slice::from_raw_parts(first, count) }
    }
}

impl Drop for InterfaceTable {
    fn drop(&mut self) {
        // SAFETY: the table came from GetIfTable2 and is freed exactly once.
        unsafe { FreeMibTable(self.0.as_ptr().cast_const().cast()) };
    }
}
