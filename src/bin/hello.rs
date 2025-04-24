#![no_main]
#![no_std]

use steppertreiber_fw as _; // global logger + panicking-behavior + memory layout

#[cortex_m_rt::entry]
fn main() -> ! {
    defmt::println!("Hello, world!");

    steppertreiber_fw::exit()
}
