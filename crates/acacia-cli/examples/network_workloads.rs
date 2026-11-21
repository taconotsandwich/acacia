#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
#[path = "network_workloads/driver.rs"]
mod driver;

fn main() {
    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    driver::main();
    #[cfg(not(all(target_os = "linux", target_arch = "x86_64")))]
    {
        eprintln!("ACACIA_BENCH_UNAVAILABLE:linux-network-isolation");
        std::process::exit(2);
    }
}
