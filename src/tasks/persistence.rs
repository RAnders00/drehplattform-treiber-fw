use defmt::*;
use embassy_stm32::{
    flash::{Blocking, FLASH_BASE, Flash},
    peripherals,
};
use embassy_sync::{blocking_mutex::raw::CriticalSectionRawMutex, channel::Channel};
use embedded_storage::nor_flash::{NorFlash, ReadNorFlash};
use littlefs2::{
    driver::Storage,
    fs::{Allocation, Filesystem},
    io::Error,
    path::Path,
};

use crate::tasks::main::{MAIN_TASK_MESSAGES, MainTaskMessage};

/// Size of `FLASH_FILESYSTEM_SECTION` in bytes.
const FLASH_FILESYSTEM_SECTION_SIZE: usize =
    <Flash as NorFlash>::ERASE_SIZE * crate::config::persistence::FILESYSTEM_SIZE_PAGES;

/// Static allocation in flash that is:
/// 1. Aligned to a flash page boundary
/// 2. A whole multiple of a flash page in size
///
/// This section is used to place the filesystem inside.
/// The linker script `link-custom.x` handles the special .flash_filesystem section.
#[unsafe(link_section = ".flash_filesystem")]
#[used]
static mut FLASH_FILESYSTEM_SECTION: [u8; FLASH_FILESYSTEM_SECTION_SIZE] =
    [0; FLASH_FILESYSTEM_SECTION_SIZE];

/// Implements the `Storage` trait for littlefs2 in our circumstances (STM32 Flash API, using the static allocation).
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
        self.flash
            .blocking_read((self.start_offset + off) as u32, buf)
            .map_err(|_| littlefs2::io::Error::IO)?;
        Ok(buf.len())
    }

    /// Write data to the storage device.
    /// Guaranteed to be called only with bufs of length a multiple of WRITE_SIZE.
    fn write(&mut self, off: usize, data: &[u8]) -> littlefs2::io::Result<usize> {
        self.flash
            .blocking_write((self.start_offset + off) as u32, data)
            .map_err(|_| littlefs2::io::Error::IO)?;
        Ok(data.len())
    }

    /// Erase data from the storage device.
    /// Guaranteed to be called only with bufs of length a multiple of BLOCK_SIZE.
    fn erase(&mut self, off: usize, len: usize) -> littlefs2::io::Result<usize> {
        self.flash
            .blocking_erase(
                (self.start_offset + off) as u32,
                (self.start_offset + off + len) as u32,
            )
            .map_err(|_| littlefs2::io::Error::IO)?;
        Ok(len)
    }
}

pub enum PersistenceTaskMessage {
    SaveCurrentMicrosteps(i32),
    SaveAngleMinimum(f32),
    SaveAngleMaximum(f32),
    RecallAll,
}

pub static PERSISTENCE_TASK_MESSAGES: Channel<CriticalSectionRawMutex, PersistenceTaskMessage, 32> =
    Channel::new();

const CURRENT_MICROSTEPS_PATH: &str = "/c\0";
const ANGLE_MINIMUM_PATH: &str = "/l\0";
const ANGLE_MAXIMUM_PATH: &str = "/u\0";

struct PersistenceTask {
    flash_peri: peripherals::FLASH,
}

impl PersistenceTask {
    fn new(flash_peri: peripherals::FLASH) -> Self {
        Self { flash_peri }
    }

    async fn run(self) -> ! {
        let flash_filesystem_section_addr = &raw const FLASH_FILESYSTEM_SECTION as usize;
        let flash_filesystem_section_offset =
            unwrap!(flash_filesystem_section_addr.checked_sub(FLASH_BASE));

        debug!(
            "[Filesystem] flash section is @ addr 0x{:08X} (offset 0x{:08X} above FLASH_BASE, which is 0x{:08X}), length 0x{:X} ({} pages, {} bytes)",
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

        let flash = Flash::new_blocking(self.flash_peri);
        // Using a StaticCell, we get &'static mut references to our FlashStorage and Allocation<FlashStorage>
        let mut flash_storage = FlashStorage::new(flash);
        let mut alloc = Allocation::new();

        let mut fs = match Filesystem::mount(&mut alloc, &mut flash_storage) {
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
        debug!("[Filesystem] available blocks: {}", available_blocks);

        loop {
            let message = PERSISTENCE_TASK_MESSAGES.receive().await;
            PersistenceTask::process_message(message, &mut fs).await;
        }
    }

    async fn process_message(
        message: PersistenceTaskMessage,
        fs: &mut Filesystem<'_, FlashStorage>,
    ) {
        match message {
            PersistenceTaskMessage::SaveCurrentMicrosteps(current_microsteps) => {
                PersistenceTask::save_value(
                    fs,
                    CURRENT_MICROSTEPS_PATH,
                    &current_microsteps.to_le_bytes(),
                );
            }
            PersistenceTaskMessage::SaveAngleMinimum(angle_minimum) => {
                PersistenceTask::save_value(fs, ANGLE_MINIMUM_PATH, &angle_minimum.to_le_bytes());
            }
            PersistenceTaskMessage::SaveAngleMaximum(angle_maximum) => {
                PersistenceTask::save_value(fs, ANGLE_MAXIMUM_PATH, &angle_maximum.to_le_bytes());
            }
            PersistenceTaskMessage::RecallAll => {
                let current_microsteps = PersistenceTask::load_value(fs, CURRENT_MICROSTEPS_PATH)
                    .map(|bytes: [u8; 4]| i32::from_le_bytes(bytes))
                    .unwrap_or(0);
                let angle_minimum = PersistenceTask::load_value(fs, ANGLE_MINIMUM_PATH)
                    .map(|bytes: [u8; 4]| f32::from_le_bytes(bytes))
                    .unwrap_or(crate::config::rotation_platform::MIN_ANGLE);
                let angle_maximum = PersistenceTask::load_value(fs, ANGLE_MAXIMUM_PATH)
                    .map(|bytes: [u8; 4]| f32::from_le_bytes(bytes))
                    .unwrap_or(crate::config::rotation_platform::MAX_ANGLE);

                MAIN_TASK_MESSAGES
                    .send(MainTaskMessage::InitialValuesFromnPersistence {
                        current_microsteps,
                        angle_minimum,
                        angle_maximum,
                    })
                    .await;
            }
        }
    }

    fn save_value(fs: &mut Filesystem<'_, FlashStorage>, path: &'static str, value: &[u8]) {
        let path_printable = &path[..path.len() - 1];

        let res = fs.open_file_with_options_and_then(
            |options| options.create(true).truncate(true).write(true),
            expect!(
                Path::from_str_with_nul(path),
                "Path::from_str_with_nul({})",
                path_printable
            ),
            |file| {
                file.write(value)?;
                Ok(())
            },
        );

        if let Err(e) = res {
            error!(
                "Failed to persist to {}: Error code {}",
                path_printable,
                e.code()
            );
        }
    }

    fn load_value<const N: usize>(
        fs: &mut Filesystem<'_, FlashStorage>,
        path: &'static str,
    ) -> Option<[u8; N]> {
        let path_printable = &path[..path.len() - 1];

        let mut result = Option::None;

        let file_op_res = fs.open_file_with_options_and_then(
            |options| options.read(true),
            expect!(
                Path::from_str_with_nul(path),
                "Path::from_str_with_nul({})",
                path_printable
            ),
            |file| {
                let file_len = file.len()?;
                if file_len != N {
                    error!("File {} did not have the expected size {}, had {} bytes instead", path_printable, N, file_len);
                    return Ok(())
                }
                let mut buf = [0u8; N];
                let bytes_read = file.read(&mut buf)?;
                if bytes_read < N {
                    error!("Reading from file {} returned less than the expected {} bytes (read {} instead)", path_printable, N, bytes_read);
                    return Ok(())
                }

                // Only on no error do we set the returned buffer to something
                result = Some(buf);
                Ok(())
            },
        );

        if let Err(e) = file_op_res {
            if e == Error::NO_SUCH_ENTRY {
                return None;
            }

            error!(
                "Failed to read from {}: Error code {}",
                path_printable,
                e.code()
            );
        }

        result
    }
}

#[embassy_executor::task]
pub async fn persistence_task(flash_peri: peripherals::FLASH) -> ! {
    PersistenceTask::new(flash_peri).run().await
}
