pub mod buttons {
    use embassy_time::Duration;

    /// The driver illuminates the buttons for this long after startup to test the LEDs work.
    pub const ILLUMINATION_TEST_DURATION: Duration = Duration::from_millis(500);
}

pub mod rotation_platform {
    use embassy_time::Duration;

    /// Minimum possible value for all angle values in the system.
    pub const MIN_ANGLE: f32 = -360f32;

    /// Maximum possible value for all angle values in the system.
    pub const MAX_ANGLE: f32 = 360f32;

    /// How many revolutions of the hand crank/motor are needed for one full
    /// revolution of the rotation platform.
    pub const WORM_GEAR_DIVISOR: u8 = 90;

    /// What microstepping mode is selected on the TMC2209 driver.
    /// e.g. a setting of 64 = 1/64 microstepping
    pub const MOTOR_DRIVER_MICROSTEPS: i32 = 64;

    /// Angle of rotation of the stepper motor per step, in degrees.
    pub const STEP_ANGLE_DEGREES: f32 = 1.8;

    /// Determines the speed of the stepper motor. This is the time
    /// between two rising edges of the step signal.
    pub const STEP_DELAY: Duration = Duration::from_micros(200);

    /// Due to various factors the resulting rotation of the platform
    /// might not have the correct direction. This constant can be set to
    /// `true` to invert the direction of the rotation.
    pub const INVERT_ROTATION: bool = false;
}

pub mod voltage {
    use embassy_time::Duration;

    /// Lower limit for the input voltage that we permit.
    /// Beyond this limit, the motor drive is disabled and an error message
    /// is displayed on the screen.
    pub const MIN_PERMISSIBLE_VOLTAGE: f32 = 21.6f32; // 24V - 10%

    /// Upper limit for the input voltage that we permit.
    /// Beyond this limit, the motor drive is disabled and an error message
    /// is displayed on the screen.
    pub const MAX_PERMISSIBLE_VOLTAGE: f32 = 26.4f32; // 24V + 10%

    /// The voltage divider (R6 + R7) needs to be measured manually to
    /// improve the accuracy of the measurements.
    /// Enter the ratio that the voltage divider actually realizes by
    /// measuring input voltage and the output voltage of the divider,
    /// then enter the ratio here as the calibration value.
    pub const DIVIDER_RATIO_CALIBRATION: f32 = 2.31f32 / 23.6f32;

    /// Sample the input voltage and update the GUI on this interval.
    pub const SAMPLE_INTERVAL: Duration = Duration::from_millis(1000);
}

/// Configuration settings related to the SCPI-like remote control interface.
pub mod scpi {
    /// Response to `*IDN?`
    pub const IDN_STRING: &str = concat!(
        "HTW Dresden,Drehplattform-Treiber,0001,",
        env!("CARGO_PKG_VERSION")
    );
}

pub mod persistence {
    /// How many pages of the MCU's flash should the embedded filesystem take up?
    /// Note: More pages will result in longer lifetime, since the wear on the flash
    /// will be spread across more pages.
    /// A page is 2048 bytes in size on the STM32F303RE.
    #[cfg(debug_assertions)]
    pub const FILESYSTEM_SIZE_PAGES: usize = 142;

    // In release mode, less space is occupied by code, thus the filesystem can be larger
    #[cfg(not(debug_assertions))]
    pub const FILESYSTEM_SIZE_PAGES: usize = 155;
}
