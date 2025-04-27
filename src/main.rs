#![no_main]
#![no_std]

use drehplattform_treiber_fw as _; // global logger + panicking-behavior + memory layout

use defmt::*;
use embassy_executor::Spawner;
use embassy_stm32::time::mhz;
use embassy_stm32::{
    gpio::{Level, Output, Speed},
    spi::Spi,
    time::khz,
    Config,
};
use embassy_time::{Delay, Duration, Timer};
use embedded_graphics::pixelcolor::raw::RawU16;
use embedded_graphics::pixelcolor::Rgb565;
use embedded_graphics::prelude::{RawData, WebColors};
use embedded_hal_bus::spi::{ExclusiveDevice, NoDelay};
use ili9341::Ili9341;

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
        // This makes use of the more precise 8 MHz external clock (HSE) provided by the onboard ST-Link
        // compared to the internal less precise 8 MHz RC oscillator (HSI).
        config.rcc.hsi = false;
        config.rcc.hse = Some(Hse {
            freq: mhz(8),
            mode: HseMode::Bypass,
        });
        // 8 MHz * 9 = 72 MHz (maximum frequency for our chip)
        config.rcc.pll = Some(Pll {
            src: PllSource::HSE,
            prediv: PllPreDiv::DIV1,
            mul: PllMul::MUL9,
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

    unwrap!(spawner.spawn(blinker(led, Duration::from_millis(1000))));

    let lcd_mosi_pin = p.PA11; // SPI2_MOSI
    let lcd_cs_pin = p.PB12; // GPIO Output (could theoretically also be SPI2_NSS)
    let lcd_dc_pin = p.PB1; // GPIO Output
    let lcd_rst_pin = p.PB15; // GPIO Output
    let lcd_backlight_pin = p.PA8; // TIM1_CH1 for PWM or GPIO Output
    let lcd_sck_pin = p.PB13; // SPI2_SCK
                              // SPI2 is connected to the APB1 bus, which runs at 36 MHz
                              // (72 MHz SYSCLK -> /1 AHB Prescaler = 72 MHz HCLK -> /2 APHB1 Prescaler = 36 MHz PCLK1)
                              // This is the maximum possible frequency for SPI2/APB1.

    let mut lcd_spi_config = embassy_stm32::spi::Config::default();
    // The ILI6341 specifies a minimum clock period of 150ns (= max. 6.67 MHz SCK)
    // The SPI frequency is derived using the SPI prescaler, which can be set
    // 2, 4, 8, 16, 32, 64, 128 or 256 (dividing the 36 MHz APB1 clock).
    // The prescaler is set to 8, which gives a frequency of 4.5 MHz.
    // See also: https://community.st.com/t5/missing-articles/how-is-my-spi-s-baudrate-calculated-using-stm32cubemx/td-p/49592
    lcd_spi_config.frequency = khz(4_500);

    // DMA1 CH5 is used for SPI2_TX (see Table 76 in reference manual RM0316)
    let spi2 = Spi::new_txonly(
        p.SPI2,
        lcd_sck_pin,
        lcd_mosi_pin,
        p.DMA1_CH5,
        lcd_spi_config,
    );
    // Data/Command pin (DC)
    let lcd_dc: Output<'_> = Output::new(lcd_dc_pin, Level::High, Speed::Low);
    // Chip Select pin (CS)
    let lcd_cs = Output::new(lcd_cs_pin, Level::High, Speed::Low);

    // The LCD is the only device on the SPI1 bus, so we can use a SpiDevice
    // implementation that always sets CS high and implements no sharing
    // of the bus with other SpiDevice instances.
    // TODO: figure out if NoDelay is correct
    let lcd_spi = unwrap!(ExclusiveDevice::new(spi2, lcd_cs, NoDelay));

    let lcd_spi_2 = display_interface_spi::SPIInterface::new(lcd_spi, lcd_dc);

    let lcd_rst = Output::new(lcd_rst_pin, Level::High, Speed::Low);
    let mut lcd = Ili9341::new(
        lcd_spi_2,
        lcd_rst,
        &mut Delay,
        ili9341::Orientation::Landscape,
        ili9341::DisplaySize240x320
    ).expect("Failed to initialize Ili9341 instance"); // unwrap! cannot be used, since DisplayError does not implement demft::Format

    let mut lcd_backlight = Output::new(lcd_backlight_pin, Level::High, Speed::Low);
    lcd_backlight.set_low();
    
    lcd.clear_screen(RawU16::from(Rgb565::CSS_SPRING_GREEN).into_inner()).expect("draw");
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
