#![no_main]
#![no_std]

use drehplattform_treiber_fw as _; // global logger + panicking-behavior + memory layout

use embassy_executor::Spawner;
use embassy_stm32::{gpio::{Level, Output, Speed}, Config};
use embassy_time::{Duration, Timer};
use defmt::*;

// #[cortex_m_rt::entry]
// fn main() -> ! {
//     let dp = pac::Peripherals::take().unwrap();
//     let mut flash = dp.FLASH.constrain();
//     let mut rcc = dp.RCC.constrain();

//     rcc
//         .cfgr
//         // Using the external oscillator
//         // Set the frequency to that of the external oscillator
//         .use_hse(8.MHz())
//         // Set the frequency for the AHB bus,
//         // which the root of every following clock peripheral
//         .hclk(72.MHz())
//         // The sysclk is equivalent to the core clock
//         .sysclk(72.MHz())
//         // The following are peripheral clocks, which are both
//         // needed to configure specific peripherals.
//         // Looking at the peripheral function parameters
//         // should give more insight, which peripheral clock is needed.
//         .pclk1(36.MHz())
//         .pclk2(72.MHz())
//         // Freeze / apply the configuration and setup all clocks
//         .freeze(&mut flash.acr);

//     let mut gpioa = dp.GPIOA.split(&mut rcc.ahb);

//     let mut pa5 = gpioa
//         .pa5
//         .into_push_pull_output(&mut gpioa.moder, &mut gpioa.otyper);
//     pa5.set_high().unwrap();

//     defmt::println!("Hello, world!");
//     drehplattform_treiber_fw::exit()
// }


#[embassy_executor::main]
async fn main(spawner: Spawner) {
    let mut config = Config::default();
    {
        use embassy_stm32::rcc::*;
        use embassy_stm32::time::mhz;
        // This makes use of the more precise 8 MHz external clock (HSE) provided by the onboard ST-Link
        // compared to the internal less precise 8 MHz RC oscillator (HSI).
        config.rcc.hsi = false;
        config.rcc.hse = Some(Hse { freq: mhz(8), mode: HseMode::Bypass  });
        // 8 MHz * 9 = 72 MHz (maximum frequency for our chip)
        config.rcc.pll = Some(Pll {
            src: PllSource::HSE,
            prediv: PllPreDiv::DIV1,
            mul: PllMul::MUL9
        });
        // Use the output of this PLL as the system clock
        config.rcc.sys = Sysclk::PLL1_P;
        // AHB and APB1 run at 72 MHz (max.), APB2 at 36 MHz (max.)
        config.rcc.ahb_pre = AHBPrescaler::DIV1;
        config.rcc.apb1_pre = APBPrescaler::DIV2;
        config.rcc.apb2_pre = APBPrescaler::DIV1;

        // For the RTC, we have an external 32.768kHz oscillator onboard that
        // we want to enable
        config.rcc.ls = LsConfig::default_lse();
    }
    let p = embassy_stm32::init(config);
    info!("Hello World!");

    let led = Output::new(p.PA5, Level::High, Speed::Low);

    unwrap!(spawner.spawn(blinker(led, Duration::from_millis(200))));
}

#[embassy_executor::task]
async fn blinker(mut led: Output<'static>, interval: Duration) {
    loop {
        led.set_high();
        Timer::after(interval).await;
        led.set_low();
        Timer::after(interval).await;
        asd();
    }
}

fn asd() {
    cortex_m::asm::nop();
}