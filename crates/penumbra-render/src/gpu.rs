//! The shared GPU context.

use crate::RenderError;

/// The GPU instance, adapter, device and queue that every renderer shares.
#[derive(Debug)]
pub struct Gpu {
    pub instance: wgpu::Instance,
    pub adapter: wgpu::Adapter,
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
}

impl Gpu {
    /// Opens a low-power adapter. `WGPU_BACKEND` and the other wgpu environment variables apply.
    pub fn new() -> Result<Self, RenderError> {
        Self::with_instance(wgpu::Instance::new(
            wgpu::InstanceDescriptor::new_without_display_handle_from_env(),
        ))
    }

    /// Opens a low-power adapter on the given instance.
    ///
    /// A surface backend passes its own instance here when it needs a display handle.
    pub fn with_instance(instance: wgpu::Instance) -> Result<Self, RenderError> {
        let adapter = pollster::block_on(request_adapter(&instance))?;
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("penumbra"),
            required_features: wgpu::Features::empty(),
            required_limits: wgpu::Limits::downlevel_defaults().using_resolution(adapter.limits()),
            ..Default::default()
        }))
        .map_err(|err| RenderError::Device(err.to_string()))?;
        Ok(Self {
            instance,
            adapter,
            device,
            queue,
        })
    }

    /// Waits until the GPU finishes all submitted work.
    pub(crate) fn wait(&self) -> Result<(), RenderError> {
        self.device
            .poll(wgpu::PollType::wait_indefinitely())
            .map(|_| ())
            .map_err(|err| RenderError::Gpu(err.to_string()))
    }

    /// Checks that a texture of this size fits the device.
    pub(crate) fn check_size(&self, width: u32, height: u32) -> Result<(), RenderError> {
        let max = self.device.limits().max_texture_dimension_2d;
        if width == 0 || height == 0 || width > max || height > max {
            return Err(RenderError::Size { width, height });
        }
        Ok(())
    }
}

async fn request_adapter(instance: &wgpu::Instance) -> Result<wgpu::Adapter, RenderError> {
    let preferred = instance
        .request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::LowPower,
            force_fallback_adapter: false,
            compatible_surface: None,
            ..Default::default()
        })
        .await;
    match preferred {
        Ok(adapter) => Ok(adapter),
        Err(_) => instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::LowPower,
                force_fallback_adapter: true,
                compatible_surface: None,
                ..Default::default()
            })
            .await
            .map_err(|err| RenderError::NoAdapter(err.to_string())),
    }
}
