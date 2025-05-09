pub mod rotation_platform {
    use embassy_time::Duration;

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
    pub const STEP_DELAY: Duration = Duration::from_micros(150);

    /// Due to various factors the resulting rotation of the platform
    /// might not have the correct direction. This constant can be set to
    /// `true` to invert the direction of the rotation.
    pub const INVERT_ROTATION: bool = false;
}
