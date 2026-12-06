//! android.hardware.light (AIDL) for Apple A11: one BACKLIGHT light, the
//! panel's apple-dsi-bl backlight device.

mod backlight;

use android_hardware_light::aidl::android::hardware::light::{
    HwLight::HwLight,
    HwLightState::HwLightState,
    ILights::{BnLights, ILights},
    LightType::LightType,
};
use backlight::{Backlight, SYSFS_BACKLIGHT};
use binder::{BinderFeatures, ExceptionCode, Interface, Status};
use log::{LevelFilter, error, info};
use std::path::Path;

const BACKLIGHT_ID: i32 = 0;

struct Lights {
    backlight: Option<Backlight>,
}

impl Interface for Lights {}

impl ILights for Lights {
    fn setLightState(&self, id: i32, state: &HwLightState) -> binder::Result<()> {
        match (&self.backlight, id) {
            (Some(bl), BACKLIGHT_ID) => bl.set_color(state.color).map(|_| ()).map_err(|e| {
                error!("writing {} brightness: {e}", bl.name());
                Status::new_exception(ExceptionCode::SERVICE_SPECIFIC, None)
            }),
            _ => Err(Status::new_exception(ExceptionCode::UNSUPPORTED_OPERATION, None)),
        }
    }

    fn getLights(&self) -> binder::Result<Vec<HwLight>> {
        Ok(self
            .backlight
            .iter()
            .map(|_| HwLight { id: BACKLIGHT_ID, ordinal: 0, r#type: LightType::BACKLIGHT })
            .collect())
    }
}

fn main() {
    logger::init(
        logger::Config::default()
            .with_tag_on_device("lights-apple")
            .with_max_level(LevelFilter::Info),
    );
    let backlight = match Backlight::find(Path::new(SYSFS_BACKLIGHT)) {
        Ok(bl) => {
            info!("backlight: {}", bl.name());
            Some(bl)
        }
        Err(e) => {
            error!("{e}; serving no lights");
            None
        }
    };
    let service = BnLights::new_binder(Lights { backlight }, BinderFeatures::default());
    let name = format!("{}/default", Lights::get_descriptor());
    binder::add_service(&name, service.as_binder()).expect("registering the lights service");
    binder::ProcessState::join_thread_pool();
}
