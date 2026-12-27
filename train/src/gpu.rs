//! The graphics card that trains.
use burn::tensor::{Device, DeviceKind};
use sorime::i18n::tr;
use wgpu::{Backends, DeviceType, Instance, InstanceDescriptor};

/// The first discrete GPU, or an integrated one if there is no other. The speech model chooses in
/// the same way.
pub fn choose() -> Result<Device, String> {
    let instance = Instance::new(InstanceDescriptor { backends: Backends::VULKAN, ..InstanceDescriptor::new_without_display_handle() });
    let kinds: Vec<_> = wait(instance.enumerate_adapters(Backends::VULKAN)).iter().map(|a| a.get_info().device_type).collect();
    if kinds.contains(&DeviceType::DiscreteGpu) {
        Ok(Device::vulkan(DeviceKind::DiscreteGpu(0)))
    } else if kinds.contains(&DeviceType::IntegratedGpu) {
        Ok(Device::vulkan(DeviceKind::IntegratedGpu(0)))
    } else {
        Err(tr("Training needs a graphics card with Vulkan, and none was found. Check that its Vulkan driver is installed."))
    }
}

/// The answer is there at once outside of browsers.
fn wait<T>(answer: impl Future<Output = T>) -> T {
    let mut answer = std::pin::pin!(answer);
    let mut context = std::task::Context::from_waker(std::task::Waker::noop());
    loop {
        if let std::task::Poll::Ready(value) = answer.as_mut().poll(&mut context) {
            return value;
        }
    }
}
