#![no_main]
#![no_std]

use drehplattform_treiber_fw as _; // global logger + panicking-behavior + memory layout

#[cortex_m_rt::entry]
fn main() -> ! {
    defmt::println!("Hello, world!");

    drehplattform_treiber_fw::exit()
}
