use crate::{HASHED, LAGS, SEARCHED};
use repacore_core::{Error, Result};
use std::time::{Duration, Instant};

pub struct Gpu {
    pub name: String,
    device: wgpu::Device,
    queue: wgpu::Queue,
    module: wgpu::ShaderModule,
}

#[derive(Debug, Clone, Copy)]
pub struct Times {
    pub upload: Duration,
    /// Computation and transfer back.
    pub compute: Duration,
}

fn bad(e: impl std::fmt::Display) -> Error {
    Error::Unsupported(format!("GPU: {e}"))
}

impl Gpu {
    pub fn new() -> Result<Self> {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let options = wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            ..Default::default()
        };
        let adapter = pollster::block_on(instance.request_adapter(&options)).map_err(bad)?;
        let descriptor = wgpu::DeviceDescriptor { memory_hints: wgpu::MemoryHints::MemoryUsage, ..Default::default() };
        let (device, queue) = pollster::block_on(adapter.request_device(&descriptor)).map_err(bad)?;
        let module = device.create_shader_module(wgpu::include_wgsl!("kernels.wgsl"));
        Ok(Self { name: adapter.get_info().name, device, queue, module })
    }

    /// At most 64 MiB at a time.
    pub fn hash(&self, d: &[u8]) -> Result<(Vec<u32>, Times)> {
        let n = d.len() / HASHED;
        self.run("hash", &d[..n * HASHED], n * 8, |p| p.dispatch_workgroups((n as u32).div_ceil(64), 1, 1))
    }

    /// At most 16 MiB at a time.
    pub fn search(&self, d: &[u8]) -> Result<(Vec<u32>, Times)> {
        let n = d.len() / SEARCHED;
        self.run("search", &d[..n * SEARCHED], n * LAGS * 4, |p| p.dispatch_workgroups(LAGS as u32 / 64, n as u32, 1))
    }

    fn run(
        &self,
        kernel: &str,
        d: &[u8],
        size: usize,
        dispatch: impl FnOnce(&mut wgpu::ComputePass),
    ) -> Result<(Vec<u32>, Times)> {
        use wgpu::BufferUsages as U;
        let start = Instant::now();
        let buffer = |size: usize, usage| {
            self.device.create_buffer(&wgpu::BufferDescriptor {
                label: None,
                size: size as u64,
                usage,
                mapped_at_creation: false,
            })
        };
        let input = buffer(d.len(), U::STORAGE | U::COPY_DST);
        let output = buffer(size, U::STORAGE | U::COPY_SRC);
        let back = buffer(size, U::COPY_DST | U::MAP_READ);
        self.queue.write_buffer(&input, 0, d);
        self.queue.submit([]);
        self.device.poll(wgpu::PollType::wait_indefinitely()).map_err(bad)?;
        let upload = start.elapsed();

        let pipeline = self.device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: None,
            layout: None,
            module: &self.module,
            entry_point: Some(kernel),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            cache: None,
        });
        let group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: input.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: output.as_entire_binding() },
            ],
        });
        let start = Instant::now();
        let mut commands = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
        {
            let mut pass =
                commands.begin_compute_pass(&wgpu::ComputePassDescriptor { label: None, timestamp_writes: None });
            pass.set_pipeline(&pipeline);
            pass.set_bind_group(0, &group, &[]);
            dispatch(&mut pass);
        }
        commands.copy_buffer_to_buffer(&output, 0, &back, 0, size as u64);
        self.queue.submit([commands.finish()]);
        back.slice(..).map_async(wgpu::MapMode::Read, |_| {});
        self.device.poll(wgpu::PollType::wait_indefinitely()).map_err(bad)?;
        let bytes = back.slice(..).get_mapped_range().map_err(bad)?;
        let words = bytes.as_chunks::<4>().0.iter().map(|&w| u32::from_le_bytes(w)).collect();
        Ok((words, Times { upload, compute: start.elapsed() }))
    }
}
