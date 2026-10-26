mod capture;
mod gradient;
mod outputs;
mod scene;

pub fn gradients(gpu: &acacia_gpu::GpuDevice) {
    gradient::qualify(gpu);
}
pub fn outputs(gpu: &acacia_gpu::GpuDevice) {
    outputs::qualify(gpu);
}
pub fn captures(gpu: &acacia_gpu::GpuDevice) {
    capture::qualify(gpu);
}
