use core::fmt::Write;
use defmt::*;
use display_interface_spi::SPIInterface;
use embassy_stm32::{
    gpio::{Level, Output, Speed},
    mode::Async,
    peripherals,
    spi::Spi,
    time::khz,
};
use embassy_sync::{blocking_mutex::raw::CriticalSectionRawMutex, signal::Signal};
use embassy_time::Delay;
use embedded_graphics::{
    mono_font::{MonoTextStyle, MonoTextStyleBuilder, iso_8859_1::FONT_10X20},
    pixelcolor::Rgb565,
    prelude::*,
    primitives::{PrimitiveStyle, Rectangle, Triangle},
    text::Text,
};
use embedded_hal_bus::spi::ExclusiveDevice;
use heapless::String;
use ili9341::Ili9341;
use num_traits::float::FloatCore;

use crate::utils::PaddedF32;

const TEXT_STYLE_NORMAL: MonoTextStyle<'static, Rgb565> = MonoTextStyleBuilder::new()
    .font(&FONT_10X20)
    .text_color(Rgb565::WHITE)
    .background_color(Rgb565::BLACK)
    .build();
const TEXT_STYLE_SELECTED: MonoTextStyle<'static, Rgb565> = MonoTextStyleBuilder::new()
    .font(&FONT_10X20)
    .text_color(Rgb565::BLACK)
    .background_color(Rgb565::WHITE)
    .build();
const TEXT_STYLE_ERROR: MonoTextStyle<'static, Rgb565> = MonoTextStyleBuilder::new()
    .font(&FONT_10X20)
    .text_color(Rgb565::RED)
    .background_color(Rgb565::BLACK)
    .build();

pub static GUI_STATE: Signal<CriticalSectionRawMutex, GuiState> = Signal::new();

#[derive(Clone, Copy, defmt::Format)]
pub struct GuiState {
    /// Target angle we are tasked to reach.
    pub angle_target: f32,
    /// Current actual angle.
    pub angle_current: f32,
    /// Safety minimum limit.
    pub angle_minimum: f32,
    /// Safety maximum limit.
    pub angle_maximum: f32,
    /// Voltage on the +24V input, in Volts. `None` initially, until the first sample is ready.
    pub last_voltage_sample: Option<f32>,
    /// Whether `last_voltage_sample` was outside the permitted range.
    pub voltage_lockout: bool,
    /// true if user inputs are currently locked through the remote control interface
    pub user_interface_locked: bool,
    /// true if the motor is currently disabled by a command from the remote
    /// interface (see `MainTask::motor_enable_wanted_remote`)
    pub motor_disabed_by_remote_interface: bool,
    /// true if `angle_target` and `angle_current` are currently zero
    pub zeroed: bool,
    /// The field that will be edited when the rotary encoder is turned.
    pub currently_editing: CurrentlyEditing,
}

#[derive(Clone, Copy, PartialEq, Eq, defmt::Format)]
pub enum CurrentlyEditing {
    AngleTarget,
    AngleMinimum,
    AngleMaximum,
}

impl CurrentlyEditing {
    pub fn next(&self) -> Self {
        match self {
            Self::AngleTarget => Self::AngleMinimum,
            Self::AngleMinimum => Self::AngleMaximum,
            Self::AngleMaximum => Self::AngleTarget,
        }
    }
}

type LcdReset = Output<'static>;
type LcdSlaveSelect = Output<'static>;
type DataCommandSignal = Output<'static>;
type LcdSpiDevice = ExclusiveDevice<Spi<'static, Async>, LcdSlaveSelect, Delay>;

struct GuiTask {
    lcd: Ili9341<SPIInterface<LcdSpiDevice, DataCommandSignal>, LcdReset>,
}

impl GuiTask {
    fn new(
        pb5: peripherals::PB5,
        pa15: peripherals::PA15,
        pb1: peripherals::PB1,
        pb15: peripherals::PB15,
        pc10: peripherals::PC10,
        spi3: peripherals::SPI3,
        dma2_ch2: peripherals::DMA2_CH2,
    ) -> Self {
        let lcd_mosi_pin = pb5; // SPI3_MOSI
        let lcd_cs_pin = pa15; // GPIO Output (could theoretically also be SPI3_NSS)
        let lcd_dc_pin = pb1; // GPIO Output
        let lcd_rst_pin = pb15; // GPIO Output
        let lcd_sck_pin = pc10; // SPI3_SCK
        // SPI3 is connected to the APB1 bus (see RM0361 Table 3), which runs at 36 MHz
        // (72 MHz SYSCLK -> /1 AHB Prescaler = 72 MHz HCLK -> /2 APHB1 Prescaler = 36 MHz PCLK1)
        // This is the maximum possible frequency for SPI3/APB1.

        let mut lcd_spi_config = embassy_stm32::spi::Config::default();
        // The ILI6341 specifies a minimum clock period of 150ns (= max. 6.67 MHz SCK)
        // The SPI frequency is derived using the SPI prescaler, which can be set
        // 2, 4, 8, 16, 32, 64, 128 or 256 (dividing the 36 MHz APB1 clock (=PCLK1)).
        // The prescaler is set to 8, which gives a frequency of 4.5 MHz.
        // See also: https://community.st.com/t5/missing-articles/how-is-my-spi-s-baudrate-calculated-using-stm32cubemx/td-p/49592
        lcd_spi_config.frequency = khz(18_000); // TODO back to 4_500

        // DMA2 CH2 is used for SPI3_TX (see Table 76 in reference manual RM0316)
        let spi2 = Spi::new_txonly(spi3, lcd_sck_pin, lcd_mosi_pin, dma2_ch2, lcd_spi_config);
        // Data/Command pin (DC)
        let lcd_dc: Output<'_> = Output::new(lcd_dc_pin, Level::High, Speed::Low);
        // Chip Select pin (CS)
        let lcd_cs = Output::new(lcd_cs_pin, Level::Low, Speed::Low);

        // The LCD is the only device on the SPI2 bus, so we can use a SpiDevice
        // implementation that always sets CS high and implements no sharing
        // of the bus with other SpiDevice instances.
        let lcd_spi = unwrap!(ExclusiveDevice::new(spi2, lcd_cs, Delay));

        let lcd_spi_2 = display_interface_spi::SPIInterface::new(lcd_spi, lcd_dc);

        let lcd_rst = Output::new(lcd_rst_pin, Level::High, Speed::Low);

        let lcd = Ili9341::new(
            lcd_spi_2,
            lcd_rst,
            &mut Delay,
            ili9341::Orientation::LandscapeFlipped,
            ili9341::DisplaySize240x320,
        )
        .expect("Failed to initialize Ili9341 instance"); // unwrap! cannot be used, since DisplayError does not implement demft::Format

        Self { lcd }
    }

    async fn run(&mut self) -> ! {
        expect!(
            self.lcd.clear_screen(Rgb565::BLACK.into_storage()),
            "LCD clear screen"
        );

        loop {
            let new_state = GUI_STATE.wait().await;
            self.render_gui(new_state);
        }
    }

    fn render_gui(&mut self, gui_state: GuiState) {
        expect!(
            Rectangle {
                top_left: Point { x: 20, y: 50 },
                size: Size {
                    width: 280,
                    height: 10,
                },
            }
            .into_styled(PrimitiveStyle::with_fill(Rgb565::RED))
            .draw(&mut self.lcd),
            "Rectangle draw 1"
        );

        let valid_angle_x_start = Self::angle_to_bar_x_position(gui_state.angle_minimum);
        let valid_angle_x_end = Self::angle_to_bar_x_position(gui_state.angle_maximum);
        let valid_angle_bar_length = valid_angle_x_end.saturating_sub(valid_angle_x_start);
        expect!(
            Rectangle {
                top_left: Point {
                    x: valid_angle_x_start as i32,
                    y: 50
                },
                size: Size {
                    width: valid_angle_bar_length,
                    height: 10
                }
            }
            .into_styled(PrimitiveStyle::with_fill(Rgb565::CSS_LIGHT_GREEN))
            .draw(&mut self.lcd),
            "Rectangle draw 2"
        );

        expect!(
            Rectangle {
                top_left: Point { x: 14, y: 43 },
                size: Size {
                    width: 293,
                    height: 7
                }
            }
            .into_styled(PrimitiveStyle::with_fill(Rgb565::BLACK))
            .draw(&mut self.lcd),
            "Triangle background angle_current"
        );
        let current_angle_x = Self::angle_to_bar_x_position(gui_state.angle_current) as i32;
        expect!(
            Triangle::new(
                Point {
                    x: current_angle_x,
                    y: 49
                },
                Point {
                    x: current_angle_x - 6,
                    y: 43
                },
                Point {
                    x: current_angle_x + 6,
                    y: 43
                },
            )
            .into_styled(PrimitiveStyle::with_fill(Rgb565::GREEN))
            .draw(&mut self.lcd),
            "drawing triangle angle_current"
        );

        expect!(
            Rectangle {
                top_left: Point { x: 14, y: 60 },
                size: Size {
                    width: 293,
                    height: 7
                }
            }
            .into_styled(PrimitiveStyle::with_fill(Rgb565::BLACK))
            .draw(&mut self.lcd),
            "Triangle background angle_target"
        );
        let target_angle_x = Self::angle_to_bar_x_position(gui_state.angle_target) as i32;
        expect!(
            Triangle::new(
                Point {
                    x: target_angle_x,
                    y: 60
                },
                Point {
                    x: target_angle_x - 6,
                    y: 66
                },
                Point {
                    x: target_angle_x + 6,
                    y: 66
                },
            )
            .into_styled(PrimitiveStyle::with_fill(Rgb565::BLUE))
            .draw(&mut self.lcd),
            "drawing triangle angle_target"
        );

        let mut current_angle_str: String<23> = String::new();
        expect!(
            core::write!(
                current_angle_str,
                "Winkel-Ist:  {} °",
                PaddedF32::<7>(gui_state.angle_current)
            ),
            "formatting current_angle_str"
        );
        expect!(
            Text::new(
                &current_angle_str,
                Point { x: 50, y: 39 },
                TEXT_STYLE_NORMAL
            )
            .draw(&mut self.lcd),
            "drawing current_angle_str"
        );

        expect!(
            Text::new(
                "Winkel-Soll:         °",
                Point { x: 50, y: 89 },
                TEXT_STYLE_NORMAL
            )
            .draw(&mut self.lcd),
            "drawing Winkel-Soll:         °"
        );
        let mut target_angle_str: String<7> = String::new();
        expect!(
            core::write!(
                target_angle_str,
                "{}",
                PaddedF32::<7>(gui_state.angle_target)
            ),
            "formatting target_angle_str"
        );
        expect!(
            Text::new(
                &target_angle_str,
                Point { x: 180, y: 89 },
                if gui_state.currently_editing == CurrentlyEditing::AngleTarget
                    && !gui_state.user_interface_locked
                {
                    TEXT_STYLE_SELECTED
                } else {
                    TEXT_STYLE_NORMAL
                },
            )
            .draw(&mut self.lcd),
            "drawing target_angle_str"
        );

        expect!(
            Rectangle {
                top_left: Point { x: 0, y: 100 },
                size: Size {
                    width: 320,
                    height: 5
                }
            }
            .into_styled(PrimitiveStyle::with_fill(Rgb565::WHITE))
            .draw(&mut self.lcd),
            "Separator draw"
        );

        let mut min_str: String<7> = String::new();
        expect!(
            core::write!(min_str, "{}", PaddedF32::<7>(gui_state.angle_minimum)),
            "formatting min_str"
        );
        expect!(
            Text::new("Min:         °", Point { x: 10, y: 134 }, TEXT_STYLE_NORMAL,)
                .draw(&mut self.lcd),
            "drawing Min:         °"
        );
        expect!(
            Text::new(
                &min_str,
                Point { x: 60, y: 134 },
                if gui_state.currently_editing == CurrentlyEditing::AngleMinimum
                    && !gui_state.user_interface_locked
                {
                    TEXT_STYLE_SELECTED
                } else {
                    TEXT_STYLE_NORMAL
                },
            )
            .draw(&mut self.lcd),
            "drawing min_str"
        );

        let mut max_str: String<7> = String::new();
        expect!(
            core::write!(max_str, "{}", PaddedF32::<7>(gui_state.angle_maximum)),
            "formatting max_str"
        );
        expect!(
            Text::new(
                "Max:         °",
                Point { x: 170, y: 134 },
                TEXT_STYLE_NORMAL,
            )
            .draw(&mut self.lcd),
            "drawing Min:         °"
        );
        expect!(
            Text::new(
                &max_str,
                Point { x: 220, y: 134 },
                if gui_state.currently_editing == CurrentlyEditing::AngleMaximum
                    && !gui_state.user_interface_locked
                {
                    TEXT_STYLE_SELECTED
                } else {
                    TEXT_STYLE_NORMAL
                },
            )
            .draw(&mut self.lcd),
            "drawing max_str"
        );

        // Voltage input line
        let mut uin_str: String<21> = String::new();
        if let Some(voltage) = gui_state.last_voltage_sample {
            expect!(
                core::write!(uin_str, "Uin:{} V (      )", PaddedF32::<6>(voltage)),
                "formatting uin_str"
            );
        } else {
            expect!(
                uin_str.write_str("Uin: ??.?? V (      )"),
                "setting uin_str"
            );
        }
        expect!(
            Text::new(&uin_str, Point { x: 10, y: 164 }, TEXT_STYLE_NORMAL).draw(&mut self.lcd),
            "drawing uin_str"
        );

        let voltage_lockout_str = if gui_state.voltage_lockout {
            "Fehler"
        } else {
            "  OK"
        };
        expect!(
            Text::new(
                voltage_lockout_str,
                Point { x: 150, y: 164 },
                if gui_state.voltage_lockout {
                    TEXT_STYLE_ERROR
                } else {
                    TEXT_STYLE_NORMAL
                }
            )
            .draw(&mut self.lcd),
            "drawing voltage_lockout_str"
        );

        expect!(
            Text::new(
                "Lokale Bedienung",
                Point { x: 10, y: 197 },
                TEXT_STYLE_NORMAL
            )
            .draw(&mut self.lcd),
            "drawing Lokale Bedienung"
        );

        expect!(
            Text::new(
                if gui_state.user_interface_locked {
                    "gesperrt   "
                } else {
                    "freigegeben"
                },
                Point { x: 180, y: 197 },
                TEXT_STYLE_NORMAL
            )
            .draw(&mut self.lcd),
            "drawing gesperrt/freigegeben"
        );

        if gui_state.motor_disabed_by_remote_interface {
            expect!(
                Text::new(
                    "Motor via SCPI deaktiviert",
                    Point { x: 10, y: 230 },
                    TEXT_STYLE_ERROR
                )
                .draw(&mut self.lcd),
                "drawing Lokale Bedienung"
            );
        }
    }

    fn angle_to_bar_x_position(angle: f32) -> u32 {
        20 + (280f32 * (angle - crate::config::rotation_platform::MIN_ANGLE)
            / (crate::config::rotation_platform::MAX_ANGLE
                - crate::config::rotation_platform::MIN_ANGLE))
            .round() as u32
    }
}

#[embassy_executor::task]
pub async fn gui_task(
    pb5: peripherals::PB5,
    pa15: peripherals::PA15,
    pb1: peripherals::PB1,
    pb15: peripherals::PB15,
    pc10: peripherals::PC10,
    spi3: peripherals::SPI3,
    dma2_ch2: peripherals::DMA2_CH2,
) {
    GuiTask::new(pb5, pa15, pb1, pb15, pc10, spi3, dma2_ch2)
        .run()
        .await
}
