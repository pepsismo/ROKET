use core::mem::{offset_of, size_of};
use core::ptr;

use crate::{BinaryImage, BinarySegment, HostError, ImageMemory};

pub const MAX_SECTIONS: usize = 32;

const IMAGE_DOS_SIGNATURE: u16 = 0x5A4D; // "MZ"
const IMAGE_NT_SIGNATURE: u32 = 0x0000_4550; // "PE\0\0"
const IMAGE_FILE_MACHINE_AMD64: u16 = 0x8664;
const IMAGE_FILE_DLL: u16 = 0x2000;
const IMAGE_NT_OPTIONAL_HDR64_MAGIC: u16 = 0x020B;

const IMAGE_DIRECTORY_ENTRY_EXPORT: usize = 0;
const IMAGE_DIRECTORY_ENTRY_IMPORT: usize = 1;
const IMAGE_DIRECTORY_ENTRY_BASERELOC: usize = 5;
const IMAGE_DIRECTORY_ENTRY_TLS: usize = 9;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct ImageTlsDirectory64 {
    pub start_address_of_raw_data: u64,
    pub end_address_of_raw_data: u64,
    pub address_of_index: u64,
    pub address_of_callbacks: u64,
    pub size_of_zero_fill: u32,
    pub characteristics: u32,
}

const _: () = assert!(size_of::<ImageTlsDirectory64>() == 40);
const _: () = assert!(offset_of!(ImageTlsDirectory64, address_of_index) == 16);
const _: () = assert!(offset_of!(ImageTlsDirectory64, size_of_zero_fill) == 32);

/// Parsed PE32+ static TLS template metadata (`IMAGE_DIRECTORY_ENTRY_TLS`).
#[derive(Debug, Clone, Copy)]
pub struct TlsTemplateInfo {
    pub raw_start: u64,
    pub raw_len: usize,
    pub zero_fill: usize,
    pub index_vaddr: u64,
    pub callbacks_vaddr: u64,
}

const IMAGE_REL_BASED_ABSOLUTE: u16 = 0;
const IMAGE_REL_BASED_DIR64: u16 = 10;
const IMAGE_ORDINAL_FLAG64: u64 = 1u64 << 63;

const IMAGE_SCN_MEM_EXECUTE: u32 = 0x2000_0000;
const IMAGE_SCN_MEM_READ: u32 = 0x4000_0000;
const IMAGE_SCN_MEM_WRITE: u32 = 0x8000_0000;
const IMAGE_SCN_MEM_DISCARDABLE: u32 = 0x0200_0000;

const USER_MAX_ADDR: u64 = 0x0000_7FFF_FFFF_FFFF;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct ImageBaseRelocation {
    pub virtual_address: u32,
    pub size_of_block: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct ImageImportDescriptor {
    pub original_first_thunk: u32,
    pub time_date_stamp: u32,
    pub forwarder_chain: u32,
    pub name: u32,
    pub first_thunk: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct ImageExportDirectory {
    pub characteristics: u32,
    pub time_date_stamp: u32,
    pub major_version: u16,
    pub minor_version: u16,
    pub name: u32,
    pub base: u32,
    pub number_of_functions: u32,
    pub number_of_names: u32,
    pub address_of_functions: u32,
    pub address_of_names: u32,
    pub address_of_name_ordinals: u32,
}

const _: () = assert!(size_of::<ImageExportDirectory>() == 40);
const _: () = assert!(offset_of!(ImageExportDirectory, base) == 16);
const _: () = assert!(offset_of!(ImageExportDirectory, address_of_name_ordinals) == 36);

const _: () = assert!(size_of::<ImageBaseRelocation>() == 8);
const _: () = assert!(offset_of!(ImageBaseRelocation, size_of_block) == 4);
const _: () = assert!(size_of::<ImageImportDescriptor>() == 20);
const _: () = assert!(offset_of!(ImageImportDescriptor, name) == 12);
const _: () = assert!(offset_of!(ImageImportDescriptor, first_thunk) == 16);

#[repr(C)]
#[derive(Clone, Copy)]
pub struct ImageDosHeader {
    pub e_magic: u16,
    pub _pad: [u8; 58],
    pub e_lfanew: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct ImageFileHeader {
    pub machine: u16,
    pub number_of_sections: u16,
    pub time_date_stamp: u32,
    pub pointer_to_symbol_table: u32,
    pub number_of_symbols: u32,
    pub size_of_optional_header: u16,
    pub characteristics: u16,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct ImageDataDirectory {
    pub virtual_address: u32,
    pub size: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct ImageOptionalHeader64 {
    pub magic: u16,
    pub major_linker_version: u8,
    pub minor_linker_version: u8,
    pub size_of_code: u32,
    pub size_of_initialized_data: u32,
    pub size_of_uninitialized_data: u32,
    pub address_of_entry_point: u32,
    pub base_of_code: u32,
    pub image_base: u64,
    pub section_alignment: u32,
    pub file_alignment: u32,
    pub major_os_version: u16,
    pub minor_os_version: u16,
    pub major_image_version: u16,
    pub minor_image_version: u16,
    pub major_subsystem_version: u16,
    pub minor_subsystem_version: u16,
    pub win32_version_value: u32,
    pub size_of_image: u32,
    pub size_of_headers: u32,
    pub check_sum: u32,
    pub subsystem: u16,
    pub dll_characteristics: u16,
    pub size_of_stack_reserve: u64,
    pub size_of_stack_commit: u64,
    pub size_of_heap_reserve: u64,
    pub size_of_heap_commit: u64,
    pub loader_flags: u32,
    pub number_of_rva_and_sizes: u32,
    pub data_directory: [ImageDataDirectory; 16],
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct ImageSectionHeader {
    pub name: [u8; 8],
    pub virtual_size: u32,
    pub virtual_address: u32,
    pub size_of_raw_data: u32,
    pub pointer_to_raw_data: u32,
    pub pointer_to_relocations: u32,
    pub pointer_to_linenumbers: u32,
    pub number_of_relocations: u16,
    pub number_of_linenumbers: u16,
    pub characteristics: u32,
}

const _: () = assert!(size_of::<ImageDosHeader>() == 64);
const _: () = assert!(offset_of!(ImageDosHeader, e_lfanew) == 0x3C);
const _: () = assert!(size_of::<ImageFileHeader>() == 20);
const _: () = assert!(offset_of!(ImageFileHeader, size_of_optional_header) == 16);
const _: () = assert!(size_of::<ImageOptionalHeader64>() == 240);
const _: () = assert!(offset_of!(ImageOptionalHeader64, address_of_entry_point) == 0x10);
const _: () = assert!(offset_of!(ImageOptionalHeader64, image_base) == 0x18);
const _: () = assert!(offset_of!(ImageOptionalHeader64, section_alignment) == 0x20);
const _: () = assert!(offset_of!(ImageOptionalHeader64, size_of_image) == 0x38);
const _: () = assert!(offset_of!(ImageOptionalHeader64, size_of_headers) == 0x3C);
const _: () = assert!(size_of::<ImageSectionHeader>() == 40);
const _: () = assert!(offset_of!(ImageSectionHeader, virtual_address) == 0x0C);
const _: () = assert!(offset_of!(ImageSectionHeader, characteristics) == 0x24);

fn read_struct_unaligned<T: Copy>(bytes: &[u8], offset: usize) -> Option<T> {
    let end = offset.checked_add(size_of::<T>())?;
    if end > bytes.len() {
        return None;
    }
    // SAFETY: `[offset, offset + size_of::<T>())` is within `bytes.len()`.
    Some(unsafe { ptr::read_unaligned(bytes.as_ptr().add(offset) as *const T) })
}

pub fn is_pe_magic(image: &[u8]) -> bool {
    let Some(dos) = read_struct_unaligned::<ImageDosHeader>(image, 0) else {
        return false;
    };
    if dos.e_magic != IMAGE_DOS_SIGNATURE {
        return false;
    }
    let lfanew = dos.e_lfanew as usize;
    read_struct_unaligned::<u32>(image, lfanew) == Some(IMAGE_NT_SIGNATURE)
}

pub fn parse_pe32plus<'a>(
    image: &'a [u8],
    load_base_override: Option<u64>,
) -> Result<BinaryImage<'a>, HostError> {
    let dos: ImageDosHeader = read_struct_unaligned(image, 0).ok_or(HostError::InvalidArgument)?;
    if dos.e_magic != IMAGE_DOS_SIGNATURE {
        return Err(HostError::InvalidArgument);
    }

    let nt_off = dos.e_lfanew as usize;
    let sig: u32 = read_struct_unaligned(image, nt_off).ok_or(HostError::InvalidArgument)?;
    if sig != IMAGE_NT_SIGNATURE {
        return Err(HostError::InvalidArgument);
    }

    let file_hdr_off = nt_off.checked_add(4).ok_or(HostError::InvalidArgument)?;
    let file_hdr: ImageFileHeader =
        read_struct_unaligned(image, file_hdr_off).ok_or(HostError::InvalidArgument)?;
    if file_hdr.machine != IMAGE_FILE_MACHINE_AMD64 {
        return Err(HostError::NotSupported);
    }

    let opt_off = file_hdr_off
        .checked_add(size_of::<ImageFileHeader>())
        .ok_or(HostError::InvalidArgument)?;
    if usize::from(file_hdr.size_of_optional_header) < size_of::<ImageOptionalHeader64>() {
        return Err(HostError::InvalidArgument);
    }

    let opt: ImageOptionalHeader64 =
        read_struct_unaligned(image, opt_off).ok_or(HostError::InvalidArgument)?;
    if opt.magic != IMAGE_NT_OPTIONAL_HDR64_MAGIC {
        return Err(HostError::NotSupported);
    }
    if opt.section_alignment < 0x1000 || !opt.section_alignment.is_power_of_two() {
        return Err(HostError::InvalidArgument);
    }

    let preferred_base = opt.image_base;
    let image_base = load_base_override.unwrap_or(preferred_base);
    if image_base == 0 || (image_base & 0xFFF) != 0 {
        return Err(HostError::BadAddress);
    }
    let image_end = image_base
        .checked_add(u64::from(opt.size_of_image))
        .ok_or(HostError::BadAddress)?;
    if image_end > USER_MAX_ADDR {
        return Err(HostError::BadAddress);
    }

    let entry_ip = image_base
        .checked_add(u64::from(opt.address_of_entry_point))
        .ok_or(HostError::BadAddress)?;
    if entry_ip >= image_end {
        return Err(HostError::BadAddress);
    }

    let export_dd = opt.data_directory[IMAGE_DIRECTORY_ENTRY_EXPORT];
    let reloc_dd = opt.data_directory[IMAGE_DIRECTORY_ENTRY_BASERELOC];
    let import_dd = opt.data_directory[IMAGE_DIRECTORY_ENTRY_IMPORT];
    let tls_dd = opt.data_directory[IMAGE_DIRECTORY_ENTRY_TLS];

    let mut segments: [Option<BinarySegment<'a>>; MAX_SECTIONS] = [None; MAX_SECTIONS];
    let mut segment_count = 0usize;

    // Segment 0: PE headers mapped read-only at `image_base`.
    let hdr_len = (opt.size_of_headers as usize).min(image.len());
    if hdr_len > 0 {
        segments[segment_count] = Some(BinarySegment {
            vaddr: image_base,
            memsz: hdr_len as u64,
            data: &image[..hdr_len],
            readable: true,
            writable: false,
            executable: false,
        });
        segment_count += 1;
    }

    let sec_table_off = opt_off
        .checked_add(usize::from(file_hdr.size_of_optional_header))
        .ok_or(HostError::InvalidArgument)?;
    let num_sections = usize::from(file_hdr.number_of_sections);
    let mut entry_in_exec = false;

    for i in 0..num_sections {
        let sec_off = sec_table_off
            .checked_add(i * size_of::<ImageSectionHeader>())
            .ok_or(HostError::InvalidArgument)?;
        let sec: ImageSectionHeader =
            read_struct_unaligned(image, sec_off).ok_or(HostError::InvalidArgument)?;

        let memsz = u64::from(sec.virtual_size.max(sec.size_of_raw_data));
        if memsz == 0 {
            continue;
        }
        // Skip DWARF/PDB `.debug_*` discardable sections while keeping `.reloc` so
        // `apply_base_relocations` can read relocation blocks from mapped memory.
        if (sec.characteristics & IMAGE_SCN_MEM_DISCARDABLE) != 0
            && (reloc_dd.virtual_address == 0 || sec.virtual_address != reloc_dd.virtual_address)
        {
            continue;
        }

        let writable = (sec.characteristics & IMAGE_SCN_MEM_WRITE) != 0;
        let executable = (sec.characteristics & IMAGE_SCN_MEM_EXECUTE) != 0;
        let readable = (sec.characteristics & IMAGE_SCN_MEM_READ) != 0;

        if writable && executable {
            return Err(HostError::PermissionDenied);
        }

        let vaddr = image_base
            .checked_add(u64::from(sec.virtual_address))
            .ok_or(HostError::BadAddress)?;
        let vend = vaddr.checked_add(memsz).ok_or(HostError::BadAddress)?;
        if vend > USER_MAX_ADDR {
            return Err(HostError::BadAddress);
        }

        let raw_start = sec.pointer_to_raw_data as usize;
        let raw_len = (sec.size_of_raw_data as usize).min(memsz as usize);
        let data = if raw_len == 0 {
            &image[0..0]
        } else {
            let raw_end = raw_start
                .checked_add(raw_len)
                .ok_or(HostError::InvalidArgument)?;
            if raw_end > image.len() {
                return Err(HostError::InvalidArgument);
            }
            &image[raw_start..raw_end]
        };

        if executable && entry_ip >= vaddr && entry_ip < vend {
            entry_in_exec = true;
        }

        if segment_count >= MAX_SECTIONS {
            return Err(HostError::OutOfMemory);
        }
        segments[segment_count] = Some(BinarySegment {
            vaddr,
            memsz,
            data,
            readable,
            writable,
            executable,
        });
        segment_count += 1;
    }

    let is_dll_no_entry =
        (file_hdr.characteristics & IMAGE_FILE_DLL) != 0 && opt.address_of_entry_point == 0;
    if !entry_in_exec && !is_dll_no_entry {
        return Err(HostError::InvalidArgument);
    }

    Ok(BinaryImage {
        entry_ip,
        preferred_base,
        image_base,
        export_dir: (export_dd.virtual_address, export_dd.size),
        reloc_dir: (reloc_dd.virtual_address, reloc_dd.size),
        import_dir: (import_dd.virtual_address, import_dd.size),
        tls_dir: (tls_dd.virtual_address, tls_dd.size),
        segment_count,
        segments,
    })
}

/// Reads the relocated `IMAGE_TLS_DIRECTORY64` from mapped user memory after base
/// relocations have been applied.
pub fn read_tls_directory(
    parsed: &BinaryImage<'_>,
    mem: &dyn ImageMemory,
) -> Result<Option<TlsTemplateInfo>, HostError> {
    let (tls_rva, tls_size) = parsed.tls_dir;
    if tls_rva == 0 || (tls_size as usize) < size_of::<ImageTlsDirectory64>() {
        return Ok(None);
    }
    let dir_va = parsed
        .image_base
        .checked_add(u64::from(tls_rva))
        .ok_or(HostError::BadAddress)?;
    let mut raw = [0u8; size_of::<ImageTlsDirectory64>()];
    mem.read_bytes(dir_va, &mut raw)?;
    // SAFETY: `raw` is exactly `size_of::<ImageTlsDirectory64>()` bytes of plain integers.
    let dir: ImageTlsDirectory64 =
        unsafe { ptr::read_unaligned(raw.as_ptr() as *const ImageTlsDirectory64) };
    if dir.end_address_of_raw_data < dir.start_address_of_raw_data {
        return Err(HostError::InvalidArgument);
    }
    let raw_len = dir
        .end_address_of_raw_data
        .saturating_sub(dir.start_address_of_raw_data) as usize;
    let zero_fill = dir.size_of_zero_fill as usize;
    // Cap absurd/corrupt templates to 64 KiB for kernel safety.
    if raw_len.saturating_add(zero_fill) > 64 * 1024 {
        return Err(HostError::InvalidArgument);
    }
    Ok(Some(TlsTemplateInfo {
        raw_start: dir.start_address_of_raw_data,
        raw_len,
        zero_fill,
        index_vaddr: dir.address_of_index,
        callbacks_vaddr: dir.address_of_callbacks,
    }))
}

const NTDLL_EXPORTS: [(&str, u32, u64); 12] = [
    ("NtReadFile", 0x0006, 0x00),
    ("NtWriteFile", 0x0008, 0x10),
    ("NtClose", 0x000F, 0x20),
    ("NtAllocateVirtualMemory", 0x0018, 0x30),
    ("NtTerminateProcess", 0x002C, 0x40),
    ("NtOpenFile", 0x0033, 0x50),
    ("NtCreateFile", 0x0055, 0x60),
    ("RtlNtStatusToDosError", 0x10CD, 0x1000),
    ("NtCreateNamedPipeFile", 0x10CE, 0x1010),
    ("NtQueryVolumeInformationFile", 0x10CF, 0x1020),
    ("NtQueryInformationProcess", 0x1107, 0x13A0),
    ("RtlGetVersion", 0x1108, 0x13B0),
];

/// `ws2_32.dll` exports: `(name, SSN, stub offset)`.
const WS2_EXPORTS: [(&str, u32, u64); 13] = [
    ("WSAStartup", 0x1020, 0x400),
    ("WSACleanup", 0x1021, 0x410),
    ("socket", 0x1010, 0x420),
    ("bind", 0x1011, 0x430),
    ("sendto", 0x1012, 0x440),
    ("recvfrom", 0x1013, 0x450),
    ("closesocket", 0x1014, 0x460),
    ("connect", 0x1015, 0x470),
    ("send", 0x1016, 0x480),
    ("recv", 0x1017, 0x490),
    ("listen", 0x1018, 0x4A0),
    ("accept", 0x1019, 0x4B0),
    ("select", 0x101A, 0x4C0),
];

/// Offset inside the 4 KiB `ntdll.dll` Ring 3 stub page where `RtlUserThreadStart`
/// launches newly created Win64 threads (`R12 = lpStartAddress, R13 = lpParameter`).
pub const NTDLL_THREAD_START_OFFSET: u64 = 0x720;

/// `advapi32.dll` Registry & Token exports: `(name, SSN, stub offset)`.
const ADVAPI32_EXPORTS: [(&str, u32, u64); 28] = [
    ("RegCreateKeyExA", 0x1050, 0x760),
    ("RegOpenKeyExA", 0x1051, 0x770),
    ("RegSetValueExA", 0x1052, 0x780),
    ("RegQueryValueExA", 0x1053, 0x790),
    ("RegDeleteValueA", 0x1054, 0x7A0),
    ("RegCloseKey", 0x1055, 0x7B0),
    ("RegCreateKeyExW", 0x1071, 0xA60),
    ("RegOpenKeyExW", 0x1072, 0xA70),
    ("RegSetValueExW", 0x1073, 0xA80),
    ("RegQueryValueExW", 0x1074, 0xA90),
    ("RegDeleteValueW", 0x1075, 0xAA0),
    ("AdjustTokenPrivileges", 0x1109, 0x13C0),
    ("CreateProcessAsUserW", 0x110A, 0x13D0),
    ("CreateProcessWithTokenW", 0x110B, 0x13E0),
    ("DuplicateTokenEx", 0x110C, 0x13F0),
    ("GetKernelObjectSecurity", 0x110D, 0x1400),
    ("GetTokenInformation", 0x110E, 0x1410),
    ("ImpersonateLoggedOnUser", 0x110F, 0x1420),
    ("LookupPrivilegeValueW", 0x1110, 0x1430),
    ("OpenProcessToken", 0x1111, 0x1440),
    ("RegDeleteKeyValueW", 0x1112, 0x1450),
    ("RegEnumKeyExW", 0x1113, 0x1460),
    ("RegEnumValueW", 0x1114, 0x1470),
    ("RegGetValueW", 0x1115, 0x1480),
    ("RegNotifyChangeKeyValue", 0x1116, 0x1490),
    ("RegSetKeyValueW", 0x1117, 0x14A0),
    ("RevertToSelf", 0x1118, 0x14B0),
    ("SetKernelObjectSecurity", 0x1119, 0x14C0),
];

/// `kernel32.dll` syscall-backed exports: `(name, SSN, stub offset)`.
const KERNEL32_SYSCALL_EXPORTS: [(&str, u32, u64); 178] = [
    ("HeapAlloc", 0x1030, 0x550),
    ("HeapFree", 0x1031, 0x560),
    ("Sleep", 0x1032, 0x570),
    ("GetTickCount64", 0x1033, 0x580),
    ("CreateFileA", 0x1034, 0x590),
    ("ReadFile", 0x1035, 0x5A0),
    ("GetCurrentDirectoryA", 0x1036, 0x5B0),
    ("SetCurrentDirectoryA", 0x1037, 0x5C0),
    ("CreateDirectoryA", 0x1038, 0x5D0),
    ("MoveFileA", 0x1039, 0x5E0),
    ("SetFilePointer", 0x103A, 0x5F0),
    ("SetEndOfFile", 0x103B, 0x600),
    ("DeleteFileA", 0x103C, 0x610),
    ("GetEnvironmentVariableA", 0x103D, 0x620),
    ("GetFileAttributesA", 0x103E, 0x630),
    ("RemoveDirectoryA", 0x103F, 0x640),
    ("FindFirstFileA", 0x1040, 0x650),
    ("FindNextFileA", 0x1041, 0x660),
    ("FindClose", 0x1042, 0x670),
    ("WaitForSingleObject", 0x1043, 0x680),
    ("CreateProcessA", 0x1044, 0x690),
    ("CreatePipe", 0x1045, 0x6A0),
    ("CreateEventA", 0x1046, 0x6B0),
    ("SetEvent", 0x1047, 0x6C0),
    ("ResetEvent", 0x1048, 0x6D0),
    ("CreateThread", 0x1049, 0x6E0),
    ("ExitThread", 0x104A, 0x6F0),
    ("CreateFileMappingA", 0x104B, 0x700),
    ("MapViewOfFile", 0x104C, 0x710),
    ("FlushViewOfFile", 0x104D, 0x740),
    ("UnmapViewOfFile", 0x104E, 0x750),
    ("VirtualProtect", 0x1056, 0x7C0),
    ("VirtualQuery", 0x1057, 0x7D0),
    ("GetModuleHandleA", 0x1058, 0x7E0),
    ("LoadLibraryA", 0x1059, 0x7F0),
    ("GetProcAddress", 0x105A, 0x800),
    ("GetExitCodeProcess", 0x105B, 0x900),
    ("MultiByteToWideChar", 0x105C, 0x910),
    ("WideCharToMultiByte", 0x105D, 0x920),
    ("CreateFileW", 0x105E, 0x930),
    ("DeleteFileW", 0x105F, 0x940),
    ("CreateDirectoryW", 0x1060, 0x950),
    ("RemoveDirectoryW", 0x1061, 0x960),
    ("GetFileAttributesW", 0x1062, 0x970),
    ("GetCurrentDirectoryW", 0x1063, 0x980),
    ("SetCurrentDirectoryW", 0x1064, 0x990),
    ("GetEnvironmentVariableW", 0x1065, 0x9A0),
    ("GetModuleHandleW", 0x1066, 0x9B0),
    ("LoadLibraryW", 0x1067, 0x9C0),
    ("GetModuleFileNameA", 0x1068, 0x9D0),
    ("GetModuleFileNameW", 0x1069, 0x9E0),
    ("GetConsoleMode", 0x106A, 0x9F0),
    ("SetConsoleMode", 0x106B, 0xA00),
    ("WriteConsoleA", 0x106C, 0xA10),
    ("WriteConsoleW", 0x106D, 0xA20),
    ("ReadConsoleA", 0x106E, 0xA30),
    ("ReadConsoleW", 0x106F, 0xA40),
    ("GetConsoleScreenBufferInfo", 0x1070, 0xA50),
    ("InitializeSRWLock", 0x109E, 0xCC0),
    ("AcquireSRWLockExclusive", 0x109F, 0xCD0),
    ("ReleaseSRWLockExclusive", 0x10A0, 0xCE0),
    ("AcquireSRWLockShared", 0x10A1, 0xCF0),
    ("ReleaseSRWLockShared", 0x10A2, 0xD00),
    ("TryAcquireSRWLockExclusive", 0x10A3, 0xD10),
    ("InitializeConditionVariable", 0x10A4, 0xD20),
    ("SleepConditionVariableSRW", 0x10A5, 0xD30),
    ("WakeConditionVariable", 0x10A6, 0xD40),
    ("WakeAllConditionVariable", 0x10A7, 0xD50),
    ("WaitForMultipleObjects", 0x10A8, 0xD60),
    ("TerminateProcess", 0x10A9, 0xD70),
    ("CreateProcessW", 0x10AA, 0xD80),
    ("GetCommandLineA", 0x10AB, 0xD90),
    ("SetFilePointerEx", 0x10AC, 0xDA0),
    ("GetFileSizeEx", 0x10AD, 0xDB0),
    ("GetFullPathNameA", 0x10AE, 0xDC0),
    ("GetFullPathNameW", 0x10AF, 0xDD0),
    ("GetFileAttributesExA", 0x10B0, 0xDE0),
    ("GetFileAttributesExW", 0x10B1, 0xDF0),
    ("FindFirstFileW", 0x10B2, 0xE00),
    ("FindNextFileW", 0x10B3, 0xE10),
    ("MoveFileExA", 0x10B4, 0xE20),
    ("MoveFileExW", 0x10B5, 0xE30),
    ("QueryPerformanceCounter", 0x10B6, 0xE40),
    ("QueryPerformanceFrequency", 0x10B7, 0xE50),
    ("GetSystemInfo", 0x10B8, 0xE60),
    ("DuplicateHandle", 0x10B9, 0xE70),
    ("HeapReAlloc", 0x10BA, 0xE80),
    ("SetConsoleCursorPosition", 0x10BB, 0xE90),
    ("SetConsoleTextAttribute", 0x10BC, 0xEA0),
    ("ReadConsoleInputA", 0x10BD, 0xEB0),
    ("ReadConsoleInputW", 0x10BE, 0xEC0),
    ("PeekConsoleInputA", 0x10BF, 0xED0),
    ("PeekConsoleInputW", 0x10C0, 0xEE0),
    ("GetNumberOfConsoleInputEvents", 0x10C1, 0xEF0),
    ("WriteConsoleOutputCharacterA", 0x10C2, 0xF00),
    ("FillConsoleOutputCharacterA", 0x10C3, 0xF10),
    ("FillConsoleOutputAttribute", 0x10C4, 0xF20),
    ("SetConsoleTitleA", 0x10C5, 0xF30),
    ("SetConsoleTitleW", 0x10C6, 0xF40),
    ("GetConsoleCP", 0x10C7, 0xF50),
    ("GetConsoleOutputCP", 0x10C8, 0xF60),
    ("SetConsoleCtrlHandler", 0x10C9, 0xF70),
    ("FlushConsoleInputBuffer", 0x10CA, 0xF80),
    ("GetConsoleCursorInfo", 0x10CB, 0xF90),
    ("SetConsoleCursorInfo", 0x10CC, 0xFA0),
    ("WaitOnAddress", 0x10D7, 0x10A0),
    ("WakeByAddressSingle", 0x10D8, 0x10B0),
    ("WakeByAddressAll", 0x10D9, 0x10C0),
    ("AddVectoredExceptionHandler", 0x10DA, 0x10D0),
    ("CancelIo", 0x10DB, 0x10E0),
    ("CompareStringOrdinal", 0x10DC, 0x10F0),
    ("CreateEventW", 0x10DD, 0x1100),
    ("CreateMutexW", 0x10DE, 0x1110),
    ("CreateToolhelp32Snapshot", 0x10DF, 0x1120),
    ("CreateWaitableTimerExW", 0x10E0, 0x1130),
    ("FindFirstFileExW", 0x10E1, 0x1140),
    ("FlsAlloc", 0x10E2, 0x1150),
    ("FlsFree", 0x10E3, 0x1160),
    ("FlsSetValue", 0x10E4, 0x1170),
    ("FormatMessageW", 0x10E5, 0x1180),
    ("FreeConsole", 0x10E6, 0x1190),
    ("GetEnvironmentStringsW", 0x10E7, 0x11A0),
    ("FreeEnvironmentStringsW", 0x10E8, 0x11B0),
    ("GetCurrentProcess", 0x10E9, 0x11C0),
    ("GetCurrentThread", 0x10EA, 0x11D0),
    ("GetFileInformationByHandle", 0x10EB, 0x11E0),
    ("GetFileInformationByHandleEx", 0x10EC, 0x11F0),
    ("GetLocalTime", 0x10ED, 0x1200),
    ("GetModuleHandleExW", 0x10EE, 0x1210),
    ("GetOverlappedResult", 0x10EF, 0x1220),
    ("GetSystemDirectoryW", 0x10F0, 0x1230),
    ("GetSystemTimePreciseAsFileTime", 0x10F1, 0x1240),
    ("GetUserDefaultUILanguage", 0x10F2, 0x1250),
    ("GetWindowsDirectoryW", 0x10F3, 0x1260),
    ("IsThreadAFiber", 0x10F4, 0x1270),
    ("Module32FirstW", 0x10F5, 0x1280),
    ("Module32NextW", 0x10F6, 0x1290),
    ("OpenProcess", 0x10F7, 0x12A0),
    ("QueryFullProcessImageNameW", 0x10F8, 0x12B0),
    ("RaiseException", 0x10F9, 0x12C0),
    ("ReadFileEx", 0x10FA, 0x12D0),
    ("RtlCaptureContext", 0x10FB, 0x12E0),
    ("RtlLookupFunctionEntry", 0x10FC, 0x12F0),
    ("RtlUnwindEx", 0x10FD, 0x1300),
    ("RtlVirtualUnwind", 0x10FE, 0x1310),
    ("SetFileInformationByHandle", 0x10FF, 0x1320),
    ("SetFileTime", 0x1100, 0x1330),
    ("SetStdHandle", 0x1101, 0x1340),
    ("SetThreadStackGuarantee", 0x1102, 0x1350),
    ("SetWaitableTimer", 0x1103, 0x1360),
    ("SleepEx", 0x1104, 0x1370),
    ("WriteFileEx", 0x1105, 0x1380),
    ("__C_specific_handler", 0x1106, 0x1390),
    ("CopyFileExW", 0x111A, 0x14D0),
    ("GetFinalPathNameByHandleW", 0x111B, 0x14E0),
    ("GetLogicalDrives", 0x111C, 0x14F0),
    ("GetTempPathW", 0x111D, 0x1500),
    ("QueryDosDeviceW", 0x111E, 0x1510),
    ("DeleteProcThreadAttributeList", 0x111F, 0x1520),
    ("FindResourceW", 0x1120, 0x1530),
    ("GetApplicationUserModelId", 0x1121, 0x1540),
    ("InitializeProcThreadAttributeList", 0x1122, 0x1550),
    ("IsProcessInJob", 0x1123, 0x1560),
    ("LoadLibraryExW", 0x1124, 0x1570),
    ("LoadResource", 0x1125, 0x1580),
    ("LockResource", 0x1126, 0x1590),
    ("OpenEventW", 0x1127, 0x15A0),
    ("OpenMutexW", 0x1128, 0x15B0),
    ("Process32FirstW", 0x1129, 0x15C0),
    ("Process32NextW", 0x112A, 0x15D0),
    ("ProcessIdToSessionId", 0x112B, 0x15E0),
    ("QueryInformationJobObject", 0x112C, 0x15F0),
    ("ReadProcessMemory", 0x112D, 0x1600),
    ("ReleaseMutex", 0x112E, 0x1610),
    ("ResumeThread", 0x112F, 0x1620),
    ("SizeofResource", 0x1130, 0x1630),
    ("UpdateProcThreadAttribute", 0x1131, 0x1640),
    ("WTSGetActiveConsoleSessionId", 0x1132, 0x1650),
];

const KERNEL32_EXPORTS: [(&str, u64); 198] = [
    ("GetStdHandle", 0x100),
    ("GetCommandLineW", 0x140),
    ("ExitProcess", 0x180),
    ("CloseHandle", 0x1C0),
    ("WriteFile", 0x200),
    ("GetLastError", 0x500),
    ("SetLastError", 0x510),
    ("GetProcessHeap", 0x520),
    ("GetCurrentProcessId", 0x538),
    ("GetCurrentThreadId", 0x544),
    ("HeapAlloc", 0x550),
    ("HeapFree", 0x560),
    ("Sleep", 0x570),
    ("GetTickCount64", 0x580),
    ("CreateFileA", 0x590),
    ("ReadFile", 0x5A0),
    ("GetCurrentDirectoryA", 0x5B0),
    ("SetCurrentDirectoryA", 0x5C0),
    ("CreateDirectoryA", 0x5D0),
    ("MoveFileA", 0x5E0),
    ("SetFilePointer", 0x5F0),
    ("SetEndOfFile", 0x600),
    ("DeleteFileA", 0x610),
    ("GetEnvironmentVariableA", 0x620),
    ("GetFileAttributesA", 0x630),
    ("RemoveDirectoryA", 0x640),
    ("FindFirstFileA", 0x650),
    ("FindNextFileA", 0x660),
    ("FindClose", 0x670),
    ("WaitForSingleObject", 0x680),
    ("CreateProcessA", 0x690),
    ("CreatePipe", 0x6A0),
    ("CreateEventA", 0x6B0),
    ("SetEvent", 0x6C0),
    ("ResetEvent", 0x6D0),
    ("CreateThread", 0x6E0),
    ("ExitThread", 0x6F0),
    ("CreateFileMappingA", 0x700),
    ("MapViewOfFile", 0x710),
    ("FlushViewOfFile", 0x740),
    ("UnmapViewOfFile", 0x750),
    ("VirtualProtect", 0x7C0),
    ("VirtualQuery", 0x7D0),
    ("GetModuleHandleA", 0x7E0),
    ("LoadLibraryA", 0x7F0),
    ("GetProcAddress", 0x800),
    ("InitializeCriticalSection", 0x810),
    ("DeleteCriticalSection", 0x820),
    ("EnterCriticalSection", 0x830),
    ("LeaveCriticalSection", 0x860),
    ("TlsAlloc", 0x870),
    ("TlsGetValue", 0x898),
    ("TlsSetValue", 0x8B0),
    ("TlsFree", 0x8D0),
    ("FreeLibrary", 0x8D8),
    ("SetUnhandledExceptionFilter", 0x8E0),
    ("GetExitCodeProcess", 0x900),
    ("MultiByteToWideChar", 0x910),
    ("WideCharToMultiByte", 0x920),
    ("CreateFileW", 0x930),
    ("DeleteFileW", 0x940),
    ("CreateDirectoryW", 0x950),
    ("RemoveDirectoryW", 0x960),
    ("GetFileAttributesW", 0x970),
    ("GetCurrentDirectoryW", 0x980),
    ("SetCurrentDirectoryW", 0x990),
    ("GetEnvironmentVariableW", 0x9A0),
    ("GetModuleHandleW", 0x9B0),
    ("LoadLibraryW", 0x9C0),
    ("GetModuleFileNameA", 0x9D0),
    ("GetModuleFileNameW", 0x9E0),
    ("GetConsoleMode", 0x9F0),
    ("SetConsoleMode", 0xA00),
    ("WriteConsoleA", 0xA10),
    ("WriteConsoleW", 0xA20),
    ("ReadConsoleA", 0xA30),
    ("ReadConsoleW", 0xA40),
    ("GetConsoleScreenBufferInfo", 0xA50),
    ("InitializeSRWLock", 0xCC0),
    ("AcquireSRWLockExclusive", 0xCD0),
    ("ReleaseSRWLockExclusive", 0xCE0),
    ("AcquireSRWLockShared", 0xCF0),
    ("ReleaseSRWLockShared", 0xD00),
    ("TryAcquireSRWLockExclusive", 0xD10),
    ("InitializeConditionVariable", 0xD20),
    ("SleepConditionVariableSRW", 0xD30),
    ("WakeConditionVariable", 0xD40),
    ("WakeAllConditionVariable", 0xD50),
    ("WaitForMultipleObjects", 0xD60),
    ("TerminateProcess", 0xD70),
    ("CreateProcessW", 0xD80),
    ("GetCommandLineA", 0xD90),
    ("SetFilePointerEx", 0xDA0),
    ("GetFileSizeEx", 0xDB0),
    ("GetFullPathNameA", 0xDC0),
    ("GetFullPathNameW", 0xDD0),
    ("GetFileAttributesExA", 0xDE0),
    ("GetFileAttributesExW", 0xDF0),
    ("FindFirstFileW", 0xE00),
    ("FindNextFileW", 0xE10),
    ("MoveFileExA", 0xE20),
    ("MoveFileExW", 0xE30),
    ("QueryPerformanceCounter", 0xE40),
    ("QueryPerformanceFrequency", 0xE50),
    ("GetSystemInfo", 0xE60),
    ("DuplicateHandle", 0xE70),
    ("HeapReAlloc", 0xE80),
    ("SetConsoleCursorPosition", 0xE90),
    ("SetConsoleTextAttribute", 0xEA0),
    ("ReadConsoleInputA", 0xEB0),
    ("ReadConsoleInputW", 0xEC0),
    ("PeekConsoleInputA", 0xED0),
    ("PeekConsoleInputW", 0xEE0),
    ("GetNumberOfConsoleInputEvents", 0xEF0),
    ("WriteConsoleOutputCharacterA", 0xF00),
    ("FillConsoleOutputCharacterA", 0xF10),
    ("FillConsoleOutputAttribute", 0xF20),
    ("SetConsoleTitleA", 0xF30),
    ("SetConsoleTitleW", 0xF40),
    ("GetConsoleCP", 0xF50),
    ("GetConsoleOutputCP", 0xF60),
    ("SetConsoleCtrlHandler", 0xF70),
    ("FlushConsoleInputBuffer", 0xF80),
    ("GetConsoleCursorInfo", 0xF90),
    ("SetConsoleCursorInfo", 0xFA0),
    ("WaitOnAddress", 0x10A0),
    ("WakeByAddressSingle", 0x10B0),
    ("WakeByAddressAll", 0x10C0),
    ("AddVectoredExceptionHandler", 0x10D0),
    ("CancelIo", 0x10E0),
    ("CompareStringOrdinal", 0x10F0),
    ("CreateEventW", 0x1100),
    ("CreateMutexW", 0x1110),
    ("CreateToolhelp32Snapshot", 0x1120),
    ("CreateWaitableTimerExW", 0x1130),
    ("FindFirstFileExW", 0x1140),
    ("FlsAlloc", 0x1150),
    ("FlsFree", 0x1160),
    ("FlsSetValue", 0x1170),
    ("FormatMessageW", 0x1180),
    ("FreeConsole", 0x1190),
    ("GetEnvironmentStringsW", 0x11A0),
    ("FreeEnvironmentStringsW", 0x11B0),
    ("GetCurrentProcess", 0x11C0),
    ("GetCurrentThread", 0x11D0),
    ("GetFileInformationByHandle", 0x11E0),
    ("GetFileInformationByHandleEx", 0x11F0),
    ("GetLocalTime", 0x1200),
    ("GetModuleHandleExW", 0x1210),
    ("GetOverlappedResult", 0x1220),
    ("GetSystemDirectoryW", 0x1230),
    ("GetSystemTimePreciseAsFileTime", 0x1240),
    ("GetUserDefaultUILanguage", 0x1250),
    ("GetWindowsDirectoryW", 0x1260),
    ("IsThreadAFiber", 0x1270),
    ("Module32FirstW", 0x1280),
    ("Module32NextW", 0x1290),
    ("OpenProcess", 0x12A0),
    ("QueryFullProcessImageNameW", 0x12B0),
    ("RaiseException", 0x12C0),
    ("ReadFileEx", 0x12D0),
    ("RtlCaptureContext", 0x12E0),
    ("RtlLookupFunctionEntry", 0x12F0),
    ("RtlUnwindEx", 0x1300),
    ("RtlVirtualUnwind", 0x1310),
    ("SetFileInformationByHandle", 0x1320),
    ("SetFileTime", 0x1330),
    ("SetStdHandle", 0x1340),
    ("SetThreadStackGuarantee", 0x1350),
    ("SetWaitableTimer", 0x1360),
    ("SleepEx", 0x1370),
    ("WriteFileEx", 0x1380),
    ("__C_specific_handler", 0x1390),
    ("CopyFileExW", 0x14D0),
    ("GetFinalPathNameByHandleW", 0x14E0),
    ("GetLogicalDrives", 0x14F0),
    ("GetTempPathW", 0x1500),
    ("QueryDosDeviceW", 0x1510),
    ("DeleteProcThreadAttributeList", 0x1520),
    ("FindResourceW", 0x1530),
    ("GetApplicationUserModelId", 0x1540),
    ("InitializeProcThreadAttributeList", 0x1550),
    ("IsProcessInJob", 0x1560),
    ("LoadLibraryExW", 0x1570),
    ("LoadResource", 0x1580),
    ("LockResource", 0x1590),
    ("OpenEventW", 0x15A0),
    ("OpenMutexW", 0x15B0),
    ("Process32FirstW", 0x15C0),
    ("Process32NextW", 0x15D0),
    ("ProcessIdToSessionId", 0x15E0),
    ("QueryInformationJobObject", 0x15F0),
    ("ReadProcessMemory", 0x1600),
    ("ReleaseMutex", 0x1610),
    ("ResumeThread", 0x1620),
    ("SizeofResource", 0x1630),
    ("UpdateProcThreadAttribute", 0x1640),
    ("WTSGetActiveConsoleSessionId", 0x1650),
];

const USER32_SYSCALL_EXPORTS: [(&str, u32, u64); 55] = [
    ("GetDC", 0x1091, 0x300),
    ("RegisterClassExA", 0x1080, 0xAB0),
    ("CreateWindowExA", 0x1081, 0xAC0),
    ("ShowWindow", 0x1082, 0xAD0),
    ("UpdateWindow", 0x1083, 0xAE0),
    ("DestroyWindow", 0x1084, 0xAF0),
    ("GetMessageA", 0x1085, 0xB00),
    ("PeekMessageA", 0x1086, 0xB10),
    ("TranslateMessage", 0x1087, 0xB20),
    ("PostMessageA", 0x1088, 0xB30),
    ("PostQuitMessage", 0x108A, 0xB40),
    ("DefWindowProcA", 0x108B, 0xB50),
    ("BeginPaint", 0x108C, 0xB60),
    ("EndPaint", 0x108D, 0xB70),
    ("InvalidateRect", 0x108E, 0xB80),
    ("GetClientRect", 0x108F, 0xB90),
    ("GetCursorPos", 0x1090, 0xBA0),
    ("DrawTextA", 0x109D, 0xCB0),
    ("FindWindowW", 0x10D0, 0x1030),
    ("FindWindowExW", 0x10D1, 0x1040),
    ("GetShellWindow", 0x10D2, 0x1050),
    ("GetWindowThreadProcessId", 0x10D3, 0x1060),
    ("IsWindowVisible", 0x10D4, 0x1070),
    ("ChangeDisplaySettingsW", 0x10D5, 0x1080),
    ("EnumDisplaySettingsW", 0x10D6, 0x1090),
    ("ChangeWindowMessageFilterEx", 0x1133, 0x1660),
    ("CreateWindowExW", 0x1134, 0x1670),
    ("DefWindowProcW", 0x1135, 0x1680),
    ("DispatchMessageW", 0x1136, 0x1690),
    ("EnumWindows", 0x1137, 0x16A0),
    ("GetAncestor", 0x1138, 0x16B0),
    ("GetClassNameW", 0x1139, 0x16C0),
    ("GetMessageW", 0x113A, 0x16D0),
    ("GetMonitorInfoW", 0x113B, 0x16E0),
    ("GetSystemMetrics", 0x113C, 0x16F0),
    ("GetWindow", 0x113D, 0x1700),
    ("GetWindowLongW", 0x113E, 0x1710),
    ("GetWindowRect", 0x113F, 0x1720),
    ("GetWindowTextLengthW", 0x1140, 0x1730),
    ("IsHungAppWindow", 0x1141, 0x1740),
    ("IsIconic", 0x1142, 0x1750),
    ("IsWindow", 0x1143, 0x1760),
    ("IsZoomed", 0x1144, 0x1770),
    ("MonitorFromWindow", 0x1145, 0x1780),
    ("RegisterClassW", 0x1146, 0x1790),
    ("RegisterHotKey", 0x1147, 0x17A0),
    ("RegisterWindowMessageW", 0x1148, 0x17B0),
    ("SendMessageTimeoutW", 0x1149, 0x17C0),
    ("SetTimer", 0x114A, 0x17D0),
    ("SetWinEventHook", 0x114B, 0x17E0),
    ("SetWindowPos", 0x114C, 0x17F0),
    ("ShowWindowAsync", 0x114D, 0x1800),
    ("SystemParametersInfoW", 0x114E, 0x1810),
    ("UnhookWinEvent", 0x114F, 0x1820),
    ("UnregisterHotKey", 0x1150, 0x1830),
];

const USER32_EXPORTS: [(&str, u64); 58] = [
    ("GetDC", 0x300),
    ("ReleaseDC", 0x310),
    ("FillRect", 0x320),
    ("RegisterClassExA", 0xAB0),
    ("CreateWindowExA", 0xAC0),
    ("ShowWindow", 0xAD0),
    ("UpdateWindow", 0xAE0),
    ("DestroyWindow", 0xAF0),
    ("GetMessageA", 0xB00),
    ("PeekMessageA", 0xB10),
    ("TranslateMessage", 0xB20),
    ("PostMessageA", 0xB30),
    ("PostQuitMessage", 0xB40),
    ("DefWindowProcA", 0xB50),
    ("BeginPaint", 0xB60),
    ("EndPaint", 0xB70),
    ("InvalidateRect", 0xB80),
    ("GetClientRect", 0xB90),
    ("GetCursorPos", 0xBA0),
    ("DispatchMessageA", 0xBB0),
    ("DrawTextA", 0xCB0),
    ("FindWindowW", 0x1030),
    ("FindWindowExW", 0x1040),
    ("GetShellWindow", 0x1050),
    ("GetWindowThreadProcessId", 0x1060),
    ("IsWindowVisible", 0x1070),
    ("ChangeDisplaySettingsW", 0x1080),
    ("EnumDisplaySettingsW", 0x1090),
    ("ChangeWindowMessageFilterEx", 0x1660),
    ("CreateWindowExW", 0x1670),
    ("DefWindowProcW", 0x1680),
    ("DispatchMessageW", 0x1690),
    ("EnumWindows", 0x16A0),
    ("GetAncestor", 0x16B0),
    ("GetClassNameW", 0x16C0),
    ("GetMessageW", 0x16D0),
    ("GetMonitorInfoW", 0x16E0),
    ("GetSystemMetrics", 0x16F0),
    ("GetWindow", 0x1700),
    ("GetWindowLongW", 0x1710),
    ("GetWindowRect", 0x1720),
    ("GetWindowTextLengthW", 0x1730),
    ("IsHungAppWindow", 0x1740),
    ("IsIconic", 0x1750),
    ("IsWindow", 0x1760),
    ("IsZoomed", 0x1770),
    ("MonitorFromWindow", 0x1780),
    ("RegisterClassW", 0x1790),
    ("RegisterHotKey", 0x17A0),
    ("RegisterWindowMessageW", 0x17B0),
    ("SendMessageTimeoutW", 0x17C0),
    ("SetTimer", 0x17D0),
    ("SetWinEventHook", 0x17E0),
    ("SetWindowPos", 0x17F0),
    ("ShowWindowAsync", 0x1800),
    ("SystemParametersInfoW", 0x1810),
    ("UnhookWinEvent", 0x1820),
    ("UnregisterHotKey", 0x1830),
];

const GDI32_SYSCALL_EXPORTS: [(&str, u32, u64); 15] = [
    ("SetTextColor", 0x1002, 0x370),
    ("SetBkColor", 0x1003, 0x380),
    ("SetBkMode", 0x1004, 0x390),
    ("TextOutA", 0x1005, 0x3A0),
    ("CreatePen", 0x1092, 0xC00),
    ("SelectObject", 0x1093, 0xC10),
    ("GetStockObject", 0x1094, 0xC20),
    ("MoveToEx", 0x1095, 0xC30),
    ("LineTo", 0x1096, 0xC40),
    ("Rectangle", 0x1097, 0xC50),
    ("SetPixel", 0x1098, 0xC60),
    ("CreateCompatibleDC", 0x1099, 0xC70),
    ("DeleteDC", 0x109A, 0xC80),
    ("CreateDIBSection", 0x109B, 0xC90),
    ("BitBlt", 0x109C, 0xCA0),
];

const GDI32_EXPORTS: [(&str, u64); 17] = [
    ("CreateSolidBrush", 0x340),
    ("DeleteObject", 0x360),
    ("SetTextColor", 0x370),
    ("SetBkColor", 0x380),
    ("SetBkMode", 0x390),
    ("TextOutA", 0x3A0),
    ("CreatePen", 0xC00),
    ("SelectObject", 0xC10),
    ("GetStockObject", 0xC20),
    ("MoveToEx", 0xC30),
    ("LineTo", 0xC40),
    ("Rectangle", 0xC50),
    ("SetPixel", 0xC60),
    ("CreateCompatibleDC", 0xC70),
    ("DeleteDC", 0xC80),
    ("CreateDIBSection", 0xC90),
    ("BitBlt", 0xCA0),
];

/// Emits Win64 Ring 3 syscall stubs for `ntdll.dll` (`0x00..0x60`) and minimal
/// Win32 wrappers for `kernel32.dll` (`0x100..0x260`) into a 4 KiB RX page.
pub fn build_ntdll_stubs(page: &mut [u8]) -> Result<(), HostError> {
    if page.len() < 8192 {
        return Err(HostError::InvalidArgument);
    }
    for &(_name, ssn, offset) in NTDLL_EXPORTS
        .iter()
        .chain(WS2_EXPORTS.iter())
        .chain(ADVAPI32_EXPORTS.iter())
        .chain(USER32_SYSCALL_EXPORTS.iter())
        .chain(GDI32_SYSCALL_EXPORTS.iter())
        .chain(KERNEL32_SYSCALL_EXPORTS.iter())
    {
        let off = offset as usize;
        let ssn_bytes = ssn.to_le_bytes();
        // 49 89 CA       mov r10, rcx
        // B8 XX XX XX XX mov eax, ssn
        // 0F 05          syscall
        // C3             ret
        let stub: [u8; 11] = [
            0x49,
            0x89,
            0xCA,
            0xB8,
            ssn_bytes[0],
            ssn_bytes[1],
            ssn_bytes[2],
            ssn_bytes[3],
            0x0F,
            0x05,
            0xC3,
        ];
        page[off..off + stub.len()].copy_from_slice(&stub);
    }

    // kernel32!GetStdHandle @ 0x100 (supports STD_INPUT_HANDLE=-10, STD_OUTPUT_HANDLE=-11, STD_ERROR_HANDLE=-12)
    #[rustfmt::skip]
    let k32_get_std_handle_full: [u8; 41] = [
        0x83, 0xF9, 0xF6,                         // cmp ecx, -10 (STD_INPUT_HANDLE)
        0x75, 0x06,                               // jne +6
        0xB8, 0x00, 0x00, 0x01, 0x00,             // mov eax, 0x00010000
        0xC3,                                     // ret
        0x83, 0xF9, 0xF5,                         // cmp ecx, -11 (STD_OUTPUT_HANDLE)
        0x75, 0x06,                               // jne +6
        0xB8, 0x04, 0x00, 0x00, 0x00,             // mov eax, 4
        0xC3,                                     // ret
        0x83, 0xF9, 0xF4,                         // cmp ecx, -12 (STD_ERROR_HANDLE)
        0x75, 0x06,                               // jne +6
        0xB8, 0x08, 0x00, 0x00, 0x00,             // mov eax, 8
        0xC3,                                     // ret
        0x48, 0xC7, 0xC0, 0xFF, 0xFF, 0xFF, 0xFF, // mov rax, -1
        0xC3,                                     // ret
    ];
    page[0x100..0x100 + k32_get_std_handle_full.len()].copy_from_slice(&k32_get_std_handle_full);

    // kernel32!GetCommandLineW @ 0x140
    #[rustfmt::skip]
    let k32_get_cmdline_w: [u8; 18] = [
        0x65, 0x48, 0x8B, 0x04, 0x25, 0x60, 0x00, 0x00, 0x00, // mov rax, gs:[0x60] (PEB)
        0x48, 0x8B, 0x40, 0x20,                               // mov rax, [rax+0x20] (ProcessParameters)
        0x48, 0x8B, 0x40, 0x78,                               // mov rax, [rax+0x78] (CommandLine.Buffer)
        0xC3,                                                 // ret
    ];
    page[0x140..0x140 + k32_get_cmdline_w.len()].copy_from_slice(&k32_get_cmdline_w);

    // kernel32!ExitProcess @ 0x180
    #[rustfmt::skip]
    let k32_exit_process: [u8; 18] = [
        0x89, 0xCA,                               // mov edx, ecx
        0x49, 0xC7, 0xC2, 0xFF, 0xFF, 0xFF, 0xFF, // mov r10, -1
        0xB8, 0x2C, 0x00, 0x00, 0x00,             // mov eax, 0x2C (NtTerminateProcess)
        0x0F, 0x05,                               // syscall
        0x0F, 0x0B,                               // ud2
    ];
    page[0x180..0x180 + k32_exit_process.len()].copy_from_slice(&k32_exit_process);

    // kernel32!CloseHandle @ 0x1C0
    #[rustfmt::skip]
    let k32_close_handle: [u8; 19] = [
        0x49, 0x89, 0xCA,             // mov r10, rcx
        0xB8, 0x0F, 0x00, 0x00, 0x00, // mov eax, 0x0F (NtClose)
        0x0F, 0x05,                   // syscall
        0x85, 0xC0,                   // test eax, eax
        0x0F, 0x94, 0xC0,             // sete al
        0x0F, 0xB6, 0xC0,             // movzx eax, al
        0xC3,                         // ret
    ];
    page[0x1C0..0x1C0 + k32_close_handle.len()].copy_from_slice(&k32_close_handle);

    // kernel32!WriteFile @ 0x200
    #[rustfmt::skip]
    let k32_write_file: [u8; 87] = [
        0x48, 0x83, 0xEC, 0x68,             // sub rsp, 0x68
        0x4C, 0x89, 0x4C, 0x24, 0x48,       // mov [rsp+0x48], r9 (lpWritten)
        0x48, 0x89, 0x54, 0x24, 0x30,       // mov [rsp+0x30], rdx (Buffer)
        0x44, 0x89, 0xC0,                   // mov eax, r8d
        0x48, 0x89, 0x44, 0x24, 0x38,       // mov [rsp+0x38], rax (Length)
        0x48, 0x8D, 0x44, 0x24, 0x50,       // lea rax, [rsp+0x50] (&iosb)
        0x48, 0x89, 0x44, 0x24, 0x28,       // mov [rsp+0x28], rax
        0x49, 0x89, 0xCA,                   // mov r10, rcx (hFile)
        0x31, 0xD2,                         // xor edx, edx
        0x45, 0x31, 0xC0,                   // xor r8d, r8d
        0x45, 0x31, 0xC9,                   // xor r9d, r9d
        0xB8, 0x08, 0x00, 0x00, 0x00,       // mov eax, 0x08 (NtWriteFile)
        0x0F, 0x05,                         // syscall
        0x85, 0xC0,                         // test eax, eax
        0x75, 0x1A,                         // jnz .Lfail (+26)
        0x48, 0x8B, 0x4C, 0x24, 0x48,       // mov rcx, [rsp+0x48]
        0x48, 0x85, 0xC9,                   // test rcx, rcx
        0x74, 0x06,                         // jz .Lok (+6)
        0x8B, 0x44, 0x24, 0x58,             // mov eax, [rsp+0x58]
        0x89, 0x01,                         // mov [rcx], eax
        0xB8, 0x01, 0x00, 0x00, 0x00,       // .Lok: mov eax, 1
        0x48, 0x83, 0xC4, 0x68,             // add rsp, 0x68
        0xC3,                               // ret
        0x31, 0xC0,                         // .Lfail: xor eax, eax
        0x48, 0x83, 0xC4, 0x68,             // add rsp, 0x68
        0xC3,                               // ret
    ];
    page[0x200..0x200 + k32_write_file.len()].copy_from_slice(&k32_write_file);

    // user32!ReleaseDC @ 0x310 -> returns 1
    #[rustfmt::skip]
    let u32_release_dc: [u8; 6] = [
        0xB8, 0x01, 0x00, 0x00, 0x00, // mov eax, 1
        0xC3,                         // ret
    ];
    page[0x310..0x310 + u32_release_dc.len()].copy_from_slice(&u32_release_dc);

    // user32!FillRect(HDC rcx, const RECT* rdx, HBRUSH r8) @ 0x320 -> win32k syscall 0x1001
    #[rustfmt::skip]
    let u32_fill_rect: [u8; 11] = [
        0x49, 0x89, 0xCA,             // mov r10, rcx
        0xB8, 0x01, 0x10, 0x00, 0x00, // mov eax, 0x1001
        0x0F, 0x05,                   // syscall
        0xC3,                         // ret
    ];
    page[0x320..0x320 + u32_fill_rect.len()].copy_from_slice(&u32_fill_rect);

    // gdi32!CreateSolidBrush(COLORREF ecx) @ 0x340 -> returns tagged brush (0x80000000 | (ecx & 0xFFFFFF))
    #[rustfmt::skip]
    let gdi_create_brush: [u8; 13] = [
        0x89, 0xC8,                         // mov eax, ecx
        0x25, 0xFF, 0xFF, 0xFF, 0x00,       // and eax, 0x00FFFFFF
        0x0D, 0x00, 0x00, 0x00, 0x80,       // or eax, 0x80000000
        0xC3,                               // ret
    ];
    page[0x340..0x340 + gdi_create_brush.len()].copy_from_slice(&gdi_create_brush);

    // gdi32!DeleteObject(HGDIOBJ rcx) @ 0x360 -> returns 1
    #[rustfmt::skip]
    let gdi_delete_obj: [u8; 6] = [
        0xB8, 0x01, 0x00, 0x00, 0x00, // mov eax, 1
        0xC3,                         // ret
    ];
    page[0x360..0x360 + gdi_delete_obj.len()].copy_from_slice(&gdi_delete_obj);

    // kernel32!GetLastError @ 0x500 -> mov eax, gs:[0x68]; ret
    #[rustfmt::skip]
    let k32_get_last_err: [u8; 9] = [
        0x65, 0x8B, 0x04, 0x25, 0x68, 0x00, 0x00, 0x00,
        0xC3,
    ];
    page[0x500..0x500 + k32_get_last_err.len()].copy_from_slice(&k32_get_last_err);

    // kernel32!SetLastError(DWORD ecx) @ 0x510 -> mov gs:[0x68], ecx; ret
    #[rustfmt::skip]
    let k32_set_last_err: [u8; 9] = [
        0x65, 0x89, 0x0C, 0x25, 0x68, 0x00, 0x00, 0x00,
        0xC3,
    ];
    page[0x510..0x510 + k32_set_last_err.len()].copy_from_slice(&k32_set_last_err);

    // kernel32!GetProcessHeap @ 0x520 -> mov rax, gs:[0x60]; mov rax, [rax+0x30]; ret
    #[rustfmt::skip]
    let k32_get_heap: [u8; 14] = [
        0x65, 0x48, 0x8B, 0x04, 0x25, 0x60, 0x00, 0x00, 0x00,
        0x48, 0x8B, 0x40, 0x30,
        0xC3,
    ];
    page[0x520..0x520 + k32_get_heap.len()].copy_from_slice(&k32_get_heap);

    // kernel32!GetCurrentProcessId @ 0x538 -> mov eax, gs:[0x40]; ret
    #[rustfmt::skip]
    let k32_get_pid: [u8; 9] = [
        0x65, 0x8B, 0x04, 0x25, 0x40, 0x00, 0x00, 0x00,
        0xC3,
    ];
    page[0x538..0x538 + k32_get_pid.len()].copy_from_slice(&k32_get_pid);

    // kernel32!GetCurrentThreadId @ 0x544 -> mov eax, gs:[0x48]; ret
    #[rustfmt::skip]
    let k32_get_tid: [u8; 9] = [
        0x65, 0x8B, 0x04, 0x25, 0x48, 0x00, 0x00, 0x00,
        0xC3,
    ];
    page[0x544..0x544 + k32_get_tid.len()].copy_from_slice(&k32_get_tid);

    // ntdll!RtlUserThreadStart @ 0x720:
    //   Entered with 16-byte-aligned RSP, R12 = lpStartAddress, R13 = lpParameter.
    //   Reserves 32-byte Win64 shadow space (`sub rsp, 0x20`), invokes `r12(r13)`,
    //   and passes the DWORD return code to `ExitThread` (`SSN = 0x104A`).
    #[rustfmt::skip]
    let rtl_user_thread_start: [u8; 24] = [
        0x48, 0x83, 0xEC, 0x20,       // sub rsp, 0x20 (32-byte Win64 shadow space)
        0x4C, 0x89, 0xE9,             // mov rcx, r13  (lpParameter)
        0x41, 0xFF, 0xD4,             // call r12      (lpStartAddress)
        0x89, 0xC1,                   // mov ecx, eax  (dwExitCode)
        0x49, 0x89, 0xCA,             // mov r10, rcx
        0xB8, 0x4A, 0x10, 0x00, 0x00, // mov eax, 0x104A (SSN_K32_EXIT_THREAD)
        0x0F, 0x05,                   // syscall
        0x0F, 0x0B,                   // ud2
    ];
    let tstart = NTDLL_THREAD_START_OFFSET as usize;
    page[tstart..tstart + rtl_user_thread_start.len()].copy_from_slice(&rtl_user_thread_start);

    // kernel32!InitializeCriticalSection @ 0x810 & DeleteCriticalSection @ 0x820
    #[rustfmt::skip]
    let cs_init: [u8; 16] = [
        0x48, 0xC7, 0x01, 0x00, 0x00, 0x00, 0x00,       // mov qword ptr [rcx], 0
        0x48, 0xC7, 0x41, 0x08, 0x00, 0x00, 0x00, 0x00, // mov qword ptr [rcx+8], 0
        0xC3,                                           // ret
    ];
    page[0x810..0x810 + cs_init.len()].copy_from_slice(&cs_init);
    page[0x820..0x820 + cs_init.len()].copy_from_slice(&cs_init);

    // kernel32!EnterCriticalSection @ 0x830 (re-entrant spinlock keyed by TEB TID gs:[0x48])
    #[rustfmt::skip]
    let cs_enter: [u8; 36] = [
        0x65, 0x8B, 0x14, 0x25, 0x48, 0x00, 0x00, 0x00, // mov edx, gs:[0x48]
        0x39, 0x11,                                     // cmp [rcx], edx
        0x74, 0x14,                                     // je .Lrec (+20 -> 0x20)
        0x31, 0xC0,                                     // .Lspin: xor eax, eax
        0xF0, 0x0F, 0xB1, 0x11,                         // lock cmpxchg [rcx], edx
        0x74, 0x04,                                     // je .Lgot (+4 -> 0x18)
        0xF3, 0x90,                                     // pause
        0xEB, 0xF4,                                     // jmp .Lspin (-12 -> 0x0C)
        0xC7, 0x41, 0x08, 0x01, 0x00, 0x00, 0x00,       // .Lgot: mov dword ptr [rcx+8], 1
        0xC3,                                           // ret
        0xFF, 0x41, 0x08,                               // .Lrec: inc dword ptr [rcx+8]
        0xC3,                                           // ret
    ];
    page[0x830..0x830 + cs_enter.len()].copy_from_slice(&cs_enter);

    // kernel32!LeaveCriticalSection @ 0x860
    #[rustfmt::skip]
    let cs_leave: [u8; 12] = [
        0xFF, 0x49, 0x08,                   // dec dword ptr [rcx+8]
        0x75, 0x06,                         // jnz +6
        0xC7, 0x01, 0x00, 0x00, 0x00, 0x00, // mov dword ptr [rcx], 0
        0xC3,                               // ret
    ];
    page[0x860..0x860 + cs_leave.len()].copy_from_slice(&cs_leave);

    // kernel32!TlsAlloc @ 0x870 (atomic slot allocator 0..63 in [peb+0x1F0])
    #[rustfmt::skip]
    let tls_alloc: [u8; 33] = [
        0x65, 0x48, 0x8B, 0x14, 0x25, 0x60, 0x00, 0x00, 0x00, // mov rdx, gs:[0x60] (PEB)
        0xB8, 0x01, 0x00, 0x00, 0x00,                         // mov eax, 1
        0xF0, 0x0F, 0xC1, 0x82, 0xF0, 0x01, 0x00, 0x00,       // lock xadd [rdx+0x1F0], eax
        0x83, 0xF8, 0x40,                                     // cmp eax, 64
        0x72, 0x05,                                           // jb +5
        0xB8, 0xFF, 0xFF, 0xFF, 0xFF,                         // mov eax, 0xFFFFFFFF
        0xC3,                                                 // ret
    ];
    page[0x870..0x870 + tls_alloc.len()].copy_from_slice(&tls_alloc);

    // kernel32!TlsGetValue(DWORD idx) @ 0x898 -> gs:[0x200 + rcx*8]
    #[rustfmt::skip]
    let tls_get: [u8; 18] = [
        0x83, 0xF9, 0x40,                                     // cmp ecx, 64
        0x73, 0x0A,                                           // jae +10
        0x65, 0x48, 0x8B, 0x04, 0xCD, 0x00, 0x02, 0x00, 0x00, // mov rax, gs:[rcx*8+0x200]
        0xC3,                                                 // ret
        0x31, 0xC0,                                           // xor eax, eax
        0xC3,                                                 // ret
    ];
    page[0x898..0x898 + tls_get.len()].copy_from_slice(&tls_get);

    // kernel32!TlsSetValue(DWORD idx, LPVOID val) @ 0x8B0 -> gs:[0x200 + rcx*8] = rdx
    #[rustfmt::skip]
    let tls_set: [u8; 23] = [
        0x83, 0xF9, 0x40,                                     // cmp ecx, 64
        0x73, 0x0F,                                           // jae +15
        0x65, 0x48, 0x89, 0x14, 0xCD, 0x00, 0x02, 0x00, 0x00, // mov gs:[rcx*8+0x200], rdx
        0xB8, 0x01, 0x00, 0x00, 0x00,                         // mov eax, 1
        0xC3,                                                 // ret
        0x31, 0xC0,                                           // xor eax, eax
        0xC3,                                                 // ret
    ];
    page[0x8B0..0x8B0 + tls_set.len()].copy_from_slice(&tls_set);

    // kernel32!TlsFree @ 0x8D0 & FreeLibrary @ 0x8D8 -> mov eax, 1; ret
    let ret_true: [u8; 6] = [0xB8, 0x01, 0x00, 0x00, 0x00, 0xC3];
    page[0x8D0..0x8D6].copy_from_slice(&ret_true);
    page[0x8D8..0x8DE].copy_from_slice(&ret_true);

    // kernel32!SetUnhandledExceptionFilter(LPTOP_LEVEL_EXCEPTION_FILTER rcx) @ 0x8E0:
    // atomically exchanges `[peb + 0x1E0]` and returns the previous filter pointer.
    #[rustfmt::skip]
    let set_uef: [u8; 20] = [
        0x65, 0x48, 0x8B, 0x14, 0x25, 0x60, 0x00, 0x00, 0x00, // mov rdx, gs:[0x60] (PEB)
        0x48, 0x89, 0xC8,                                     // mov rax, rcx
        0x48, 0x87, 0x82, 0xE0, 0x01, 0x00, 0x00,             // xchg [rdx+0x1E0], rax
        0xC3,                                                 // ret
    ];
    page[0x8E0..0x8E0 + set_uef.len()].copy_from_slice(&set_uef);

    // user32!DispatchMessageA(const MSG *rcx) @ 0xBB0:
    //   Queries `lpfnWndProc` for `msg->hwnd` via `SSN = 0x1089` and invokes
    //   `lpfnWndProc(msg->hwnd, msg->message, msg->wParam, msg->lParam)` directly
    //   in Ring 3 with 16-byte stack alignment and 32-byte Win64 shadow space.
    #[rustfmt::skip]
    let u32_dispatch_msg: [u8; 53] = [
        0x48, 0x85, 0xC9,                   // 0x00: test rcx, rcx
        0x74, 0x2D,                         // 0x03: jz .Lret0 (+45 -> 0x32)
        0x53,                               // 0x05: push rbx (aligns RSP to 16B)
        0x48, 0x83, 0xEC, 0x20,             // 0x06: sub rsp, 0x20 (32B shadow space)
        0x48, 0x89, 0xCB,                   // 0x0A: mov rbx, rcx
        0x4C, 0x8B, 0x13,                   // 0x0D: mov r10, [rbx] (hwnd)
        0xB8, 0x89, 0x10, 0x00, 0x00,       // 0x10: mov eax, 0x1089 (SSN_U32_GET_WNDPROC)
        0x0F, 0x05,                         // 0x15: syscall -> rax = lpfnWndProc
        0x48, 0x85, 0xC0,                   // 0x17: test rax, rax
        0x74, 0x10,                         // 0x1A: jz .Ldone (+16 -> 0x2C)
        0x48, 0x8B, 0x0B,                   // 0x1C: mov rcx, [rbx]      (hwnd)
        0x8B, 0x53, 0x08,                   // 0x1F: mov edx, [rbx + 8]  (message)
        0x4C, 0x8B, 0x43, 0x10,             // 0x22: mov r8,  [rbx + 16] (wParam)
        0x4C, 0x8B, 0x4B, 0x18,             // 0x26: mov r9,  [rbx + 24] (lParam)
        0xFF, 0xD0,                         // 0x2A: call rax
        0x48, 0x83, 0xC4, 0x20,             // 0x2C: .Ldone: add rsp, 0x20
        0x5B,                               // 0x30: pop rbx
        0xC3,                               // 0x31: ret
        0x31, 0xC0,                         // 0x32: .Lret0: xor eax, eax
        0xC3,                               // 0x34: ret
    ];
    page[0xBB0..0xBB0 + u32_dispatch_msg.len()].copy_from_slice(&u32_dispatch_msg);

    Ok(())
}

/// Resolves a built-in system DLL export name against the stub page at `stub_page_vaddr`
/// (used by `kernel32!GetProcAddress`).
pub fn lookup_builtin_export(fn_name: &str, stub_page_vaddr: u64) -> Option<u64> {
    for &(name, off) in KERNEL32_EXPORTS
        .iter()
        .chain(USER32_EXPORTS.iter())
        .chain(GDI32_EXPORTS.iter())
    {
        if name == fn_name {
            return Some(stub_page_vaddr + off);
        }
    }
    for &(name, _ssn, off) in NTDLL_EXPORTS
        .iter()
        .chain(ADVAPI32_EXPORTS.iter())
        .chain(WS2_EXPORTS.iter())
    {
        if name == fn_name {
            return Some(stub_page_vaddr + off);
        }
    }
    None
}

pub fn apply_base_relocations(
    parsed: &BinaryImage<'_>,
    mem: &mut dyn ImageMemory,
) -> Result<usize, HostError> {
    let delta = parsed.image_base.wrapping_sub(parsed.preferred_base);
    let (reloc_rva, reloc_size) = parsed.reloc_dir;
    if delta == 0 || reloc_rva == 0 || reloc_size == 0 {
        return Ok(0);
    }

    let mut applied = 0usize;
    let mut offset = 0u32;

    while offset + 8 <= reloc_size {
        let block_addr = parsed
            .image_base
            .checked_add(u64::from(reloc_rva))
            .and_then(|a| a.checked_add(u64::from(offset)))
            .ok_or(HostError::BadAddress)?;

        let mut hdr_raw = [0u8; 8];
        mem.read_bytes(block_addr, &mut hdr_raw)?;
        let page_rva = u32::from_le_bytes([hdr_raw[0], hdr_raw[1], hdr_raw[2], hdr_raw[3]]);
        let block_size = u32::from_le_bytes([hdr_raw[4], hdr_raw[5], hdr_raw[6], hdr_raw[7]]);

        if block_size < 8 || offset.checked_add(block_size).is_none_or(|e| e > reloc_size) {
            return Err(HostError::InvalidArgument);
        }

        let entry_count = ((block_size - 8) / 2) as usize;
        for i in 0..entry_count {
            let entry_addr = block_addr + 8 + (i * 2) as u64;
            let mut eraw = [0u8; 2];
            mem.read_bytes(entry_addr, &mut eraw)?;
            let entry = u16::from_le_bytes(eraw);
            let rel_type = entry >> 12;
            let rel_off = u64::from(entry & 0x0FFF);

            match rel_type {
                IMAGE_REL_BASED_ABSOLUTE => {}
                IMAGE_REL_BASED_DIR64 => {
                    let target = parsed
                        .image_base
                        .checked_add(u64::from(page_rva))
                        .and_then(|a| a.checked_add(rel_off))
                        .ok_or(HostError::BadAddress)?;
                    let cur = mem.read_u64(target)?;
                    mem.write_u64(target, cur.wrapping_add(delta))?;
                    applied += 1;
                }
                _ => return Err(HostError::NotSupported),
            }
        }

        offset += block_size;
    }

    Ok(applied)
}

fn read_c_string(mem: &dyn ImageMemory, vaddr: u64, out: &mut [u8]) -> Result<usize, HostError> {
    for (i, slot) in out.iter_mut().enumerate() {
        let mut b = [0u8; 1];
        mem.read_bytes(vaddr.checked_add(i as u64).ok_or(HostError::BadAddress)?, &mut b)?;
        if b[0] == 0 {
            return Ok(i);
        }
        *slot = b[0];
    }
    Err(HostError::InvalidArgument)
}

fn read_u32_mem(mem: &dyn ImageMemory, vaddr: u64) -> Result<u32, HostError> {
    let mut raw = [0u8; 4];
    mem.read_bytes(vaddr, &mut raw)?;
    Ok(u32::from_le_bytes(raw))
}

fn read_u16_mem(mem: &dyn ImageMemory, vaddr: u64) -> Result<u16, HostError> {
    let mut raw = [0u8; 2];
    mem.read_bytes(vaddr, &mut raw)?;
    Ok(u16::from_le_bytes(raw))
}

pub fn resolve_dll_export_by_ordinal(
    mem: &dyn ImageMemory,
    dll_base: u64,
    export_dir: (u32, u32),
    ordinal: u16,
) -> Result<u64, HostError> {
    let (exp_rva, exp_size) = export_dir;
    if exp_rva == 0 || (exp_size as usize) < size_of::<ImageExportDirectory>() {
        return Err(HostError::NotSupported);
    }
    let mut raw = [0u8; 40];
    mem.read_bytes(dll_base + u64::from(exp_rva), &mut raw)?;
    let base_ord = u32::from_le_bytes([raw[16], raw[17], raw[18], raw[19]]);
    let num_funcs = u32::from_le_bytes([raw[20], raw[21], raw[22], raw[23]]);
    let funcs_rva = u32::from_le_bytes([raw[28], raw[29], raw[30], raw[31]]);
    let ord_u32 = u32::from(ordinal);
    if ord_u32 < base_ord {
        return Err(HostError::NotSupported);
    }
    let func_idx = ord_u32 - base_ord;
    if func_idx >= num_funcs {
        return Err(HostError::NotSupported);
    }
    let fn_rva = read_u32_mem(mem, dll_base + u64::from(funcs_rva) + u64::from(func_idx) * 4)?;
    if fn_rva == 0 {
        return Err(HostError::NotSupported);
    }
    Ok(dll_base + u64::from(fn_rva))
}

pub fn resolve_dll_export_by_name(
    mem: &dyn ImageMemory,
    dll_base: u64,
    export_dir: (u32, u32),
    target_name: &str,
) -> Result<u64, HostError> {
    let (exp_rva, exp_size) = export_dir;
    if exp_rva == 0 || (exp_size as usize) < size_of::<ImageExportDirectory>() {
        return Err(HostError::NotSupported);
    }
    let mut raw = [0u8; 40];
    mem.read_bytes(dll_base + u64::from(exp_rva), &mut raw)?;
    let num_funcs = u32::from_le_bytes([raw[20], raw[21], raw[22], raw[23]]);
    let num_names = u32::from_le_bytes([raw[24], raw[25], raw[26], raw[27]]);
    let funcs_rva = u32::from_le_bytes([raw[28], raw[29], raw[30], raw[31]]);
    let names_rva = u32::from_le_bytes([raw[32], raw[33], raw[34], raw[35]]);
    let ords_rva = u32::from_le_bytes([raw[36], raw[37], raw[38], raw[39]]);

    let mut name_buf = [0u8; 64];
    for i in 0..num_names.min(4096) {
        let name_rva = read_u32_mem(mem, dll_base + u64::from(names_rva) + u64::from(i) * 4)?;
        let nlen = read_c_string(mem, dll_base + u64::from(name_rva), &mut name_buf)?;
        if let Ok(s) = core::str::from_utf8(&name_buf[..nlen]) {
            if s == target_name {
                let func_idx = u32::from(read_u16_mem(
                    mem,
                    dll_base + u64::from(ords_rva) + u64::from(i) * 2,
                )?);
                if func_idx >= num_funcs {
                    return Err(HostError::InvalidArgument);
                }
                let fn_rva = read_u32_mem(
                    mem,
                    dll_base + u64::from(funcs_rva) + u64::from(func_idx) * 4,
                )?;
                if fn_rva == 0 {
                    return Err(HostError::NotSupported);
                }
                return Ok(dll_base + u64::from(fn_rva));
            }
        }
    }
    Err(HostError::NotSupported)
}

/// Redirects Windows API Set contracts and CRT aliases onto their concrete DLLs.
pub fn canonicalize_dll_name(dll_name: &str) -> &str {
    let base = dll_name.rsplit(['\\', '/']).next().unwrap_or(dll_name);
    let b = base.as_bytes();
    let starts_ic = |prefix: &[u8]| b.len() >= prefix.len() && b[..prefix.len()].eq_ignore_ascii_case(prefix);
    if starts_ic(b"api-ms-win-core-") {
        "kernel32.dll"
    } else if starts_ic(b"api-ms-win-security-") || starts_ic(b"api-ms-win-service-") {
        "advapi32.dll"
    } else if starts_ic(b"api-ms-win-crt-")
        || base.eq_ignore_ascii_case("ucrtbase.dll")
        || base.eq_ignore_ascii_case("vcruntime140.dll")
        || base.eq_ignore_ascii_case("msvcr120.dll")
    {
        "msvcrt.dll"
    } else if base.eq_ignore_ascii_case("combase.dll")
        || base.eq_ignore_ascii_case("oleaut32.dll")
    {
        "ole32.dll"
    } else if starts_ic(b"ext-ms-win-ntuser-") {
        "user32.dll"
    } else if starts_ic(b"ext-ms-win-gdi-") {
        "gdi32.dll"
    } else {
        dll_name
    }
}

pub fn resolve_iat_with_loader<F>(
    parsed: &BinaryImage<'_>,
    mem: &mut dyn ImageMemory,
    stub_page_vaddr: u64,
    mut load_external_dll: F,
) -> Result<usize, HostError>
where
    F: FnMut(&str, &mut dyn ImageMemory) -> Result<(u64, (u32, u32)), HostError>,
{
    let (import_rva, import_size) = parsed.import_dir;
    if import_rva == 0 || import_size == 0 {
        return Ok(0);
    }

    let mut resolved = 0usize;
    let desc_size = size_of::<ImageImportDescriptor>() as u32;
    let mut off = 0u32;

    while off + desc_size <= import_size {
        let desc_addr = parsed
            .image_base
            .checked_add(u64::from(import_rva))
            .and_then(|a| a.checked_add(u64::from(off)))
            .ok_or(HostError::BadAddress)?;

        let mut raw = [0u8; 20];
        mem.read_bytes(desc_addr, &mut raw)?;
        let orig_first_thunk = u32::from_le_bytes([raw[0], raw[1], raw[2], raw[3]]);
        let name_rva = u32::from_le_bytes([raw[12], raw[13], raw[14], raw[15]]);
        let first_thunk = u32::from_le_bytes([raw[16], raw[17], raw[18], raw[19]]);

        if name_rva == 0 && first_thunk == 0 {
            break;
        }

        let mut dll_buf = [0u8; 64];
        let dll_len = read_c_string(mem, parsed.image_base + u64::from(name_rva), &mut dll_buf)?;
        let dll_name = core::str::from_utf8(&dll_buf[..dll_len]).map_err(|_| HostError::InvalidArgument)?;
        let canon = canonicalize_dll_name(dll_name);
        let is_ntdll = canon.eq_ignore_ascii_case("ntdll.dll");
        let is_kernel32 = canon.eq_ignore_ascii_case("kernel32.dll")
            || canon.eq_ignore_ascii_case("kernelbase.dll");
        let is_advapi32 = canon.eq_ignore_ascii_case("advapi32.dll");
        let is_user32 = canon.eq_ignore_ascii_case("user32.dll");
        let is_gdi32 = canon.eq_ignore_ascii_case("gdi32.dll");
        let is_ws2 = canon.eq_ignore_ascii_case("ws2_32.dll");
        let ext_dll =
            if !is_ntdll && !is_kernel32 && !is_advapi32 && !is_user32 && !is_gdi32 && !is_ws2 {
                Some(load_external_dll(canon, mem)?)
            } else {
                None
            };

        let lookup_rva = if orig_first_thunk != 0 {
            orig_first_thunk
        } else {
            first_thunk
        };

        let mut idx = 0u64;
        loop {
            let lookup_addr = parsed.image_base + u64::from(lookup_rva) + idx * 8;
            let iat_addr = parsed.image_base + u64::from(first_thunk) + idx * 8;
            let thunk = mem.read_u64(lookup_addr)?;
            if thunk == 0 {
                break;
            }
            if (thunk & IMAGE_ORDINAL_FLAG64) != 0 {
                let ord = (thunk & 0xFFFF) as u16;
                let stub_addr = if let Some((dll_base, exp_dir)) = ext_dll {
                    resolve_dll_export_by_ordinal(mem, dll_base, exp_dir, ord)?
                } else {
                    let ord_off = if is_ws2 {
                        match ord {
                            1 => Some(0x4B0),   // accept
                            2 => Some(0x430),   // bind
                            3 => Some(0x460),   // closesocket
                            4 => Some(0x470),   // connect
                            13 => Some(0x4A0),  // listen
                            16 => Some(0x490),  // recv
                            17 => Some(0x450),  // recvfrom
                            18 => Some(0x4C0),  // select
                            19 => Some(0x480),  // send
                            20 => Some(0x440),  // sendto
                            23 => Some(0x420),  // socket
                            115 => Some(0x400), // WSAStartup
                            116 => Some(0x410), // WSACleanup
                            _ => None,
                        }
                    } else {
                        None
                    };
                    ord_off
                        .map(|off| stub_page_vaddr + off)
                        .ok_or(HostError::NotSupported)?
                };
                mem.write_u64(iat_addr, stub_addr)?;
                resolved += 1;
                idx += 1;
                continue;
            }

            let name_addr = parsed.image_base + (thunk & 0x7FFF_FFFF) + 2;
            let mut fn_buf = [0u8; 64];
            let fn_len = read_c_string(mem, name_addr, &mut fn_buf)?;
            let fn_name = core::str::from_utf8(&fn_buf[..fn_len]).map_err(|_| HostError::InvalidArgument)?;

            let mut matched_stub: Option<u64> = None;
            if is_ntdll {
                for &(export_name, _ssn, stub_off) in &NTDLL_EXPORTS {
                    if export_name == fn_name {
                        matched_stub = Some(stub_page_vaddr + stub_off);
                        break;
                    }
                }
            } else if is_kernel32 {
                for &(export_name, stub_off) in &KERNEL32_EXPORTS {
                    if export_name == fn_name {
                        matched_stub = Some(stub_page_vaddr + stub_off);
                        break;
                    }
                }
            } else if is_advapi32 {
                for &(export_name, _ssn, stub_off) in &ADVAPI32_EXPORTS {
                    if export_name == fn_name {
                        matched_stub = Some(stub_page_vaddr + stub_off);
                        break;
                    }
                }
            } else if is_user32 {
                for &(export_name, stub_off) in &USER32_EXPORTS {
                    if export_name == fn_name {
                        matched_stub = Some(stub_page_vaddr + stub_off);
                        break;
                    }
                }
            } else if is_gdi32 {
                for &(export_name, stub_off) in &GDI32_EXPORTS {
                    if export_name == fn_name {
                        matched_stub = Some(stub_page_vaddr + stub_off);
                        break;
                    }
                }
            } else if is_ws2 {
                for &(export_name, _ssn, stub_off) in &WS2_EXPORTS {
                    if export_name == fn_name {
                        matched_stub = Some(stub_page_vaddr + stub_off);
                        break;
                    }
                }
            } else if let Some((dll_base, exp_dir)) = ext_dll {
                matched_stub = Some(resolve_dll_export_by_name(mem, dll_base, exp_dir, fn_name)?);
            }

            let stub_addr = matched_stub.ok_or(HostError::NotSupported)?;
            mem.write_u64(iat_addr, stub_addr)?;
            resolved += 1;
            idx += 1;
        }

        off += desc_size;
    }

    Ok(resolved)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn canonicalizes_windows_api_sets() {
        assert_eq!(
            canonicalize_dll_name("api-ms-win-core-synch-l1-2-0.dll"),
            "kernel32.dll"
        );
        assert_eq!(
            canonicalize_dll_name("api-ms-win-security-base-l1-1-0.dll"),
            "advapi32.dll"
        );
        assert_eq!(
            canonicalize_dll_name("api-ms-win-crt-string-l1-1-0.dll"),
            "msvcrt.dll"
        );
        assert_eq!(canonicalize_dll_name("ucrtbase.dll"), "msvcrt.dll");
        assert_eq!(canonicalize_dll_name("vcruntime140.dll"), "msvcrt.dll");
        assert_eq!(
            canonicalize_dll_name("ext-ms-win-ntuser-window-l1-1-0.dll"),
            "user32.dll"
        );
        assert_eq!(
            canonicalize_dll_name("ext-ms-win-gdi-dc-l1-2-0.dll"),
            "gdi32.dll"
        );
        assert_eq!(canonicalize_dll_name("roket_ext.dll"), "roket_ext.dll");
        assert_eq!(canonicalize_dll_name("oleaut32.dll"), "ole32.dll");
        // Multibyte UTF-8 must never panic on byte-boundary slicing.
        let non_ascii = "abcdefghijklmno\u{3024}.dll";
        assert_eq!(canonicalize_dll_name(non_ascii), non_ascii);
    }

    struct VecMem {
        base: u64,
        data: [u8; 4096],
    }

    impl ImageMemory for VecMem {
        fn read_bytes(&self, vaddr: u64, dst: &mut [u8]) -> Result<(), HostError> {
            let off = (vaddr - self.base) as usize;
            dst.copy_from_slice(&self.data[off..off + dst.len()]);
            Ok(())
        }
        fn write_u64(&mut self, vaddr: u64, val: u64) -> Result<(), HostError> {
            let off = (vaddr - self.base) as usize;
            self.data[off..off + 8].copy_from_slice(&val.to_le_bytes());
            Ok(())
        }
    }

    #[test]
    fn rejects_non_pe_magic() {
        assert!(!is_pe_magic(b"\x7FELF\x02\x01"));
        assert_eq!(
            parse_pe32plus(b"not-a-pe", None).unwrap_err(),
            HostError::InvalidArgument
        );
    }

    #[test]
    fn applies_dir64_relocation() {
        let mut mem = VecMem {
            base: 0x2_0000_0000,
            data: [0u8; 4096],
        };
        // Target qword at RVA 0x100 holds preferred pointer 0x1_4000_1234
        mem.data[0x100..0x108].copy_from_slice(&0x1_4000_1234u64.to_le_bytes());
        // Reloc block at RVA 0x200: page_rva = 0x0, size = 12, entries = [DIR64|0x100, ABSOLUTE|0]
        mem.data[0x200..0x204].copy_from_slice(&0u32.to_le_bytes());
        mem.data[0x204..0x208].copy_from_slice(&12u32.to_le_bytes());
        mem.data[0x208..0x20A].copy_from_slice(&((10u16 << 12) | 0x100).to_le_bytes());
        mem.data[0x20A..0x20C].copy_from_slice(&0u16.to_le_bytes());

        let parsed = BinaryImage {
            entry_ip: 0x2_0000_1000,
            preferred_base: 0x1_4000_0000,
            image_base: 0x2_0000_0000,
            export_dir: (0, 0),
            reloc_dir: (0x200, 12),
            import_dir: (0, 0),
            tls_dir: (0, 0),
            segment_count: 0,
            segments: [None; MAX_SECTIONS],
        };

        let count = apply_base_relocations(&parsed, &mut mem).unwrap();
        assert_eq!(count, 1);
        let patched = u64::from_le_bytes(mem.data[0x100..0x108].try_into().unwrap());
        assert_eq!(patched, 0x2_0000_1234);
    }

    #[test]
    fn resolves_dll_export_by_name_and_ordinal() {
        let mut mem = VecMem {
            base: 0x3_0000_0000,
            data: [0u8; 4096],
        };
        // Export directory at RVA 0x100 (40 bytes)
        let exp = ImageExportDirectory {
            characteristics: 0,
            time_date_stamp: 0,
            major_version: 0,
            minor_version: 0,
            name: 0x300,
            base: 1,
            number_of_functions: 2,
            number_of_names: 1,
            address_of_functions: 0x200,
            address_of_names: 0x220,
            address_of_name_ordinals: 0x240,
        };
        // SAFETY: Test buffer has 4096 bytes and offset 0x100 fits `ImageExportDirectory` (40 bytes).
        unsafe {
            ptr::write_unaligned(
                mem.data.as_mut_ptr().add(0x100) as *mut ImageExportDirectory,
                exp,
            );
        }
        // Functions RVA table: [0] -> 0x1050, [1] -> 0x1080
        mem.data[0x200..0x204].copy_from_slice(&0x1050u32.to_le_bytes());
        mem.data[0x204..0x208].copy_from_slice(&0x1080u32.to_le_bytes());
        // Name RVA table: [0] -> 0x320 ("roket_dll_mix\0") -> ordinal index 1
        mem.data[0x220..0x224].copy_from_slice(&0x320u32.to_le_bytes());
        mem.data[0x240..0x242].copy_from_slice(&1u16.to_le_bytes());
        mem.data[0x320..0x32E].copy_from_slice(b"roket_dll_mix\0");

        let by_name =
            resolve_dll_export_by_name(&mem, 0x3_0000_0000, (0x100, 40), "roket_dll_mix").unwrap();
        assert_eq!(by_name, 0x3_0000_1080);

        let by_ord = resolve_dll_export_by_ordinal(&mem, 0x3_0000_0000, (0x100, 40), 1).unwrap();
        assert_eq!(by_ord, 0x3_0000_1050);
    }
}
