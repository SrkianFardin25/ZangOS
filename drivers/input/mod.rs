//! The devices a person uses directly: the keyboard today, and the other input
//! devices Linux keeps here.
//!
//! Linux keeps this in `linux-7.3.10/drivers/input/`: the input core, the
//! keyboard drivers under `keyboard/`, and the serial controllers they talk
//! through under `serio/`.

pub mod keyboard;
