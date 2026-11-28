use super::{GpuContext, GpuOptions};
use crate::rt_scene;
use anyhow::{Context, Result, anyhow};

impl GpuContext {
    pub async fn new_async(
        instance: wgpu::Instance,
        surface: Option<&wgpu::Surface<'_>>,
        options: GpuOptions,
    ) -> Result<Self> {
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                force_fallback_adapter: false,
                compatible_surface: surface,
                apply_limit_buckets: false,
            })
            .await
            .map_err(|e| anyhow!("no GPU adapter: {e}"))?;
        let info = adapter.get_info();
        let adapter_features = adapter.features();
        let down = adapter.get_downlevel_capabilities();
        if !down.flags.contains(wgpu::DownlevelFlags::INDIRECT_EXECUTION) {
            return Err(anyhow!("adapter {} lacks DownlevelFlags::INDIRECT_EXECUTION; indirect draws impossible", info.name));
        }
        if !down.flags.contains(wgpu::DownlevelFlags::VERTEX_STORAGE) {
            return Err(anyhow!("adapter {} lacks DownlevelFlags::VERTEX_STORAGE; the vertex shader reads the object table", info.name));
        }
        let mut wanted = wgpu::Features::empty();
        let indirect_count =
            adapter_features.contains(wgpu::Features::MULTI_DRAW_INDIRECT_COUNT) && !options.force_no_indirect_count;
        if indirect_count {
            wanted |= wgpu::Features::MULTI_DRAW_INDIRECT_COUNT;
        }
        let count_emulation = !indirect_count && !options.force_no_count_emulation;
        let bounded_draws = count_emulation && options.bounded_draws;
        let timestamps = adapter_features.contains(wgpu::Features::TIMESTAMP_QUERY);
        if timestamps {
            wanted |= wgpu::Features::TIMESTAMP_QUERY;
        }
        let first_instance = adapter_features.contains(wgpu::Features::INDIRECT_FIRST_INSTANCE);
        if !first_instance {
            return Err(anyhow!(
                "adapter {} lacks Features::INDIRECT_FIRST_INSTANCE, which this renderer uses to pass the object index to the shaders (no fallback is implemented: it would need a per-vertex object id)",
                info.name
            ));
        }
        wanted |= wgpu::Features::INDIRECT_FIRST_INSTANCE;
        let bc = adapter_features.contains(wgpu::Features::TEXTURE_COMPRESSION_BC);
        if bc {
            wanted |= wgpu::Features::TEXTURE_COMPRESSION_BC;
        }
        if adapter_features.contains(wgpu::Features::CLIP_DISTANCES) {
            wanted |= wgpu::Features::CLIP_DISTANCES;
        }
        let ray_query = rt_scene::wanted() && info.backend == wgpu::Backend::Metal && adapter_features.contains(wgpu::Features::EXPERIMENTAL_RAY_QUERY);
        if ray_query {
            wanted |= wgpu::Features::EXPERIMENTAL_RAY_QUERY;
        }
        let limits = adapter.limits();
        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor {
                label: Some("eo-device"),
                required_features: wanted,
                required_limits: limits,
                experimental_features: if ray_query { unsafe { wgpu::ExperimentalFeatures::enabled() } } else { wgpu::ExperimentalFeatures::disabled() },
                ..Default::default()
            })
            .await
            .context("request_device")?;
        device.set_device_lost_callback(|reason, message| {
            eprintln!("gpu: device lost ({reason:?}): {message}");
        });
        Ok(Self {
            instance,
            adapter,
            device,
            queue,
            info,
            adapter_features,
            enabled_features: wanted,
            indirect_count,
            count_emulation,
            bounded_draws,
            timestamps,
            first_instance,
            options,
            bc,
            ray_query,
        })
    }
}