use embassy_stm32::{exti::ExtiInput, gpio::Level};
use embassy_time::{Duration, Instant, Timer};
use defmt::*;

/// Debounces an EXTI input pin (input with interrupt).
///
/// Note: This implementation only works correctly if something is either
/// constantly polling this input or if it is continuously observed through
/// any of the `async` methods. This is because the debounce cooldown period
/// is only started when the pin level is observed to change by this struct,
/// which does not happen without method calls into this struct.
pub struct DebouncedExtiInput<'a> {
    input: ExtiInput<'a>,
    debounce_duration_high_to_low: Duration,
    debounce_duration_low_to_high: Duration,
    debounced_level: Level,
    earliest_next_transition: Instant,
}

impl<'a> DebouncedExtiInput<'a> {
    pub fn new(input: ExtiInput<'a>, debounce_duration: Duration) -> Self {
        let level = input.get_level();
        Self {
            input,
            debounce_duration_high_to_low: debounce_duration,
            debounce_duration_low_to_high: debounce_duration,
            debounced_level: level,
            earliest_next_transition: Instant::now(),
        }
    }

    pub fn new_asymmetric(
        input: ExtiInput<'a>,
        debounce_duration_high_to_low: Duration,
        debounce_duration_low_to_high: Duration,
    ) -> Self {
        let level = input.get_level();
        Self {
            input,
            debounce_duration_high_to_low,
            debounce_duration_low_to_high,
            debounced_level: level,
            earliest_next_transition: Instant::now(),
        }
    }

    /// Get whether the pin is high.
    pub fn is_high(&mut self) -> bool {
        self.get_level() == Level::High
    }

    /// Get whether the pin is low.
    pub fn is_low(&mut self) -> bool {
        self.get_level() == Level::Low
    }

    /// Get the pin level.
    pub fn get_level(&mut self) -> Level {
        if Instant::now() >= self.earliest_next_transition {
            // Only consider a fresh value if we are not in the debounce period
            let fresh_level = self.input.get_level();
            match (self.debounced_level, fresh_level) {
                (Level::High, Level::High) => {} // no change
                (Level::Low, Level::Low) => {}   // no change
                (Level::Low, Level::High) => {
                    // low to high transition observed
                    // start debounce timer
                    self.earliest_next_transition =
                        Instant::now() + self.debounce_duration_low_to_high;
                    self.debounced_level = fresh_level;
                }
                (Level::High, Level::Low) => {
                    // high to low transition observed
                    // start debounce timer
                    self.earliest_next_transition =
                        Instant::now() + self.debounce_duration_high_to_low;
                    self.debounced_level = fresh_level;
                }
            }
        }

        self.debounced_level
    }

    /// Asynchronously wait until the pin is high.
    ///
    /// This returns immediately if the pin is already high.
    pub async fn wait_for_high(&mut self) {
        if Instant::now() < self.earliest_next_transition {
            // We are in the debounce period, so we only consider the saved state
            if self.debounced_level == Level::High {
                return;
            }

            // Pin is low, we need to wait for the debounce period to end
            // before we consider the physical pin level again
            Timer::at(self.earliest_next_transition).await;
        }

        self.input.wait_for_high().await;
        self.earliest_next_transition = Instant::now() + self.debounce_duration_low_to_high;
        self.debounced_level = Level::High;
    }

    /// Asynchronously wait until the pin is low.
    ///
    /// This returns immediately if the pin is already low.
    pub async fn wait_for_low(&mut self) {
        if Instant::now() < self.earliest_next_transition {
            // We are in the debounce period, so we only consider the saved state
            if self.debounced_level == Level::Low {
                return;
            }

            // Pin is high, we need to wait for the debounce period to end
            // before we consider the physical pin level again
            Timer::at(self.earliest_next_transition).await;
        }

        self.input.wait_for_low().await;
        self.earliest_next_transition = Instant::now() + self.debounce_duration_high_to_low;
        self.debounced_level = Level::Low;
    }

    /// Asynchronously wait until the pin sees a rising edge.
    ///
    /// If the pin is already high, it will wait for it to go low then back high.
    pub async fn wait_for_rising_edge(&mut self) {
        if Instant::now() < self.earliest_next_transition {
            // We are in the debounce period.
            // State transitions cannot happen while we are in the debounce period,
            // thus we always need to wait in this case.
            Timer::at(self.earliest_next_transition).await;

            // Pin made the desired transition during the debounce period
            if self.debounced_level == Level::Low && self.input.is_high() {
                self.earliest_next_transition = Instant::now() + self.debounce_duration_low_to_high;
                self.debounced_level = Level::High;
                return;
            }
        }

        // else: Pin is still the state that it went to when this debounce started
        // thus we now need to wait for an edge on the pin.
        self.input.wait_for_rising_edge().await;
        self.earliest_next_transition = Instant::now() + self.debounce_duration_low_to_high;
        self.debounced_level = Level::High;
    }

    /// Asynchronously wait until the pin sees a falling edge.
    ///
    /// If the pin is already low, it will wait for it to go high then back low.
    pub async fn wait_for_falling_edge(&mut self) {
        if Instant::now() < self.earliest_next_transition {
            // We are in the debounce period.
            // State transitions cannot happen while we are in the debounce period,
            // thus we always need to wait in this case.
            Timer::at(self.earliest_next_transition).await;

            // Pin made the desired transition during the debounce period
            if self.debounced_level == Level::High && self.input.is_low() {
                self.earliest_next_transition = Instant::now() + self.debounce_duration_high_to_low;
                self.debounced_level = Level::Low;
                return;
            }
        }

        // else: Pin is still the state that it went to when this debounce started
        // thus we now need to wait for an edge on the pin.
        self.input.wait_for_falling_edge().await;
        self.earliest_next_transition = Instant::now() + self.debounce_duration_high_to_low;
        self.debounced_level = Level::Low;
    }

    /// Asynchronously wait until the pin sees any edge (either rising or falling).
    ///
    /// Returns `Level::HIGH` if we observed a rising edge, `Level::LOW` if we observed a
    /// falling edge.
    pub async fn wait_for_any_edge(&mut self) -> Level {
        if Instant::now() < self.earliest_next_transition {
            // We are in the debounce period.
            // State transitions cannot happen while we are in the debounce period,
            // thus we always need to wait in this case.
            Timer::at(self.earliest_next_transition).await;

            // Pin made a transition during the debounce period?
            let fresh_level = self.input.get_level();
            if self.debounced_level == Level::High && fresh_level == Level::Low {
                self.earliest_next_transition = Instant::now() + self.debounce_duration_high_to_low;
                self.debounced_level = Level::Low;
                return Level::Low;
            }
            if self.debounced_level == Level::Low && fresh_level == Level::High {
                self.earliest_next_transition = Instant::now() + self.debounce_duration_low_to_high;
                self.debounced_level = Level::High;
                return Level::High;
            }
        }

        // else: Pin is still the state that it went to when this debounce started
        // thus we now need to wait for an edge on the pin.
        let initial_level = self.input.get_level();
        self.input.wait_for_any_edge().await;
        // Note: This approach of sampling the state before the wait and then using the inverse afterwards
        // prevents us from sampling the pin state right when it is bouncing - in the the time after the first
        // edge is detected.
        let changed_to_level = match initial_level {
            Level::High => Level::Low,
            Level::Low => Level::High,
        };
        if changed_to_level == Level::High {
            self.earliest_next_transition = Instant::now() + self.debounce_duration_low_to_high;
        } else {
            self.earliest_next_transition = Instant::now() + self.debounce_duration_high_to_low;
        }
        self.debounced_level = changed_to_level;
        changed_to_level
    }
}
