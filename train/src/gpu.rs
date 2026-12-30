//! The graphics card that trains.
use burn_tensor::{Device, DeviceKind, DeviceType};
use sorime::i18n::tr;

/// The first discrete GPU, or an integrated one if there is no other. The speech model chooses in
/// the same way.
pub fn choose() -> Result<Device, String> {
    let there = Device::enumerate(DeviceType::Vulkan);
    let wanted = [DeviceKind::DiscreteGpu(0), DeviceKind::IntegratedGpu(0)].map(Device::vulkan);
    let none = || tr("Training needs a graphics card with Vulkan, and none was found. Check that its Vulkan driver is installed.");
    wanted.into_iter().find(|d| there.contains(d)).ok_or_else(none)
}
