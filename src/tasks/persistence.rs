// TODO: maybe delete me.

use core::hint::black_box;

use defmt::*;
use embassy_stm32::{
    flash::{Blocking, FLASH_BASE, Flash},
    peripherals,
};
use embedded_storage::nor_flash::{NorFlash, ReadNorFlash};
use generic_array::ArrayLength;
use littlefs2::{
    driver::Storage,
    fs::{Allocation, Filesystem},
};
use typenum::Unsigned;

struct PersistenceTask {}

impl PersistenceTask {}

const FLASH_FILESYSTEM_SECTION_SIZE: usize =
    <Flash as NorFlash>::ERASE_SIZE * crate::config::persistence::FILESYSTEM_SIZE_PAGES;

#[unsafe(link_section = ".flash_filesystem")]
#[used]
static mut FLASH_FILESYSTEM_SECTION: [u8; FLASH_FILESYSTEM_SECTION_SIZE] =
    [0; FLASH_FILESYSTEM_SECTION_SIZE];

struct FlashStorage {
    flash: Flash<'static, Blocking>,
    start_offset: usize,
}

impl FlashStorage {
    fn new(flash: Flash<'static, Blocking>) -> Self {
        let flash_filesystem_section_addr = &raw const FLASH_FILESYSTEM_SECTION as usize;
        let flash_filesystem_section_offset =
            unwrap!(flash_filesystem_section_addr.checked_sub(FLASH_BASE));

        debug!(
            "[Flash] Initializing FlashStorage. start_offset=0x{:08X} READ_SIZE={} WRITE_SIZE={} BLOCK_SIZE={} BLOCK_COUNT={} BLOCK_CYCLES={}",
            flash_filesystem_section_offset,
            Self::READ_SIZE,
            Self::WRITE_SIZE,
            Self::BLOCK_SIZE,
            Self::BLOCK_COUNT,
            Self::BLOCK_CYCLES
        );

        Self {
            flash,
            start_offset: flash_filesystem_section_offset,
        }
    }
}

impl Storage for FlashStorage {
    /// Minimum size of block read in bytes. Not in superblock
    const READ_SIZE: usize = <Flash as ReadNorFlash>::READ_SIZE;

    /// Minimum size of block write in bytes. Not in superblock
    const WRITE_SIZE: usize = <Flash as NorFlash>::WRITE_SIZE;

    /// Size of an erasable block in bytes, as unsigned typenum.
    /// Must be a multiple of both `READ_SIZE` and `WRITE_SIZE`.
    /// [At least 128](https://github.com/littlefs-project/littlefs/issues/264#issuecomment-519963153). Stored in superblock.
    const BLOCK_SIZE: usize = <Flash as NorFlash>::ERASE_SIZE;

    /// Number of erasable blocks.
    /// Hence storage capacity is `BLOCK_COUNT * BLOCK_SIZE`
    const BLOCK_COUNT: usize = crate::config::persistence::FILESYSTEM_SIZE_PAGES;

    /// Suggested values are 100-1000, higher is more performant but
    /// less wear-leveled.  Default of -1 disables wear-leveling.
    /// Value zero is invalid, must be positive or -1.
    const BLOCK_CYCLES: isize = 100;

    /// littlefs uses a read cache, a write cache, and one cache per per file.
    /// Must be a multiple of `READ_SIZE` (=1) and `WRITE_SIZE` (=8).
    /// Must be a factor of `BLOCK_SIZE` (=2048).
    type CACHE_SIZE = typenum::U16;

    /// Size of the lookahead buffer used by littlefs, measured in multiples of 8 bytes.
    type LOOKAHEAD_SIZE = typenum::U4;

    /// Read data from the storage device.
    /// Guaranteed to be called only with bufs of length a multiple of READ_SIZE.
    fn read(&mut self, off: usize, buf: &mut [u8]) -> littlefs2::io::Result<usize> {
        debug!("[Flash] Reading from off=0x{:08X} len={}", off, buf.len());

        self.flash
            .blocking_read((self.start_offset + off) as u32, buf)
            .map_err(|_| littlefs2::io::Error::IO)?;
        Ok(buf.len())
    }

    /// Write data to the storage device.
    /// Guaranteed to be called only with bufs of length a multiple of WRITE_SIZE.
    fn write(&mut self, off: usize, data: &[u8]) -> littlefs2::io::Result<usize> {
        debug!("[Flash] Writing to off=0x{:08X} len={}", off, data.len());

        self.flash
            .blocking_write((self.start_offset + off) as u32, data)
            .map_err(|_| littlefs2::io::Error::IO)?;
        Ok(data.len())
    }

    /// Erase data from the storage device.
    /// Guaranteed to be called only with bufs of length a multiple of BLOCK_SIZE.
    fn erase(&mut self, off: usize, len: usize) -> littlefs2::io::Result<usize> {
        debug!("[Flash] Erasing at off=0x{:08X} len={}", off, len);

        self.flash
            .blocking_erase(
                (self.start_offset + off) as u32,
                (self.start_offset + off + len) as u32,
            )
            .map_err(|_| littlefs2::io::Error::IO)?;
        Ok(len)
    }
}

#[embassy_executor::task]
pub async fn persistence_task(flash_peri: peripherals::FLASH) {
    let flash_filesystem_section_addr = &raw const FLASH_FILESYSTEM_SECTION as usize;
    let flash_filesystem_section_offset =
        unwrap!(flash_filesystem_section_addr.checked_sub(FLASH_BASE));

    debug!(
        "Filesystem @ addr 0x{:08X} (offset 0x{:08X} above FLASH_BASE, which is 0x{:08X}), length 0x{:X} ({} pages, {} bytes)",
        flash_filesystem_section_addr,
        flash_filesystem_section_offset,
        FLASH_BASE,
        FLASH_FILESYSTEM_SECTION_SIZE,
        crate::config::persistence::FILESYSTEM_SIZE_PAGES,
        FLASH_FILESYSTEM_SECTION_SIZE
    );
    defmt::assert_eq!(
        flash_filesystem_section_offset % <Flash as NorFlash>::ERASE_SIZE,
        0,
        "The section in flash reserved for the filesystem must be aligned to flash page boundaries ({} bytes)",
        <Flash as NorFlash>::ERASE_SIZE
    );
    defmt::assert_eq!(
        unsafe { FLASH_FILESYSTEM_SECTION[..].len() } % <Flash as NorFlash>::ERASE_SIZE,
        0,
        "The section in flash reserved for the filesystem must be a whole multiple of the page size ({} bytes).",
        <Flash as NorFlash>::ERASE_SIZE
    );

    let flash = Flash::new_blocking(flash_peri);
    let mut flash_storage = FlashStorage::new(flash);

    let mut alloc = Allocation::new();
    let fs = match Filesystem::mount(&mut alloc, &mut flash_storage) {
        Ok(fs) => fs,
        Err(e) => {
            info!(
                "[Filesystem] Failed to mount on first try (error code {}). Trying to format and then mounting afterwards.",
                e.code()
            );
            expect!(
                Filesystem::format(&mut flash_storage),
                "Failed to format filesystem"
            );
            let fs = expect!(
                Filesystem::mount(&mut alloc, &mut flash_storage),
                "Failed to mount filesystem"
            );
            fs
        }
    };

    let available_blocks = fs.available_blocks().unwrap();
    debug!("[Filesystem] available_blocks: {}", available_blocks);

    // // may use common `OpenOptions`
    // let mut buf = [0u8; 11];
    // fs.open_file_with_options_and_then(
    //     |options| options.read(true).write(true).create(true),
    //     path!("example.txt"),
    //     |file| {
    //         file.write(b"Why is black smoke coming out?!")?;
    //         file.seek(SeekFrom::End(-24)).unwrap();
    //         assert_eq!(file.read(&mut buf)?, 11);
    //         Ok(())
    //     },
    // )
    // .unwrap();
    // assert_eq!(&buf, b"black smoke");
}
