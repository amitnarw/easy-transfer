// Spike: can an unpackaged Rust binary drive Windows Mobile Hotspot
// via WinRT NetworkOperatorTetheringManager?
// Usage: hotspot-spike [status|on|off]   (on = start, hold 15s, stop)
use windows::Networking::Connectivity::NetworkInformation;
use windows::Networking::NetworkOperators::{
    NetworkOperatorTetheringManager, TetheringWiFiBand,
};
use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};

fn manager() -> windows::core::Result<NetworkOperatorTetheringManager> {
    let profile = NetworkInformation::GetInternetConnectionProfile()?;
    NetworkOperatorTetheringManager::CreateFromConnectionProfile(&profile)
}

fn status_name(v: i32) -> &'static str {
    match v {
        0 => "Success", 1 => "Unknown", 2 => "MobileBroadbandDeviceOff",
        3 => "WiFiDeviceOff", 4 => "EntitlementCheckTimeout",
        5 => "EntitlementCheckFailure", 6 => "OperationInProgress",
        7 => "BluetoothDeviceOff", 8 => "NetworkLimitedConnectivity",
        9 => "AlreadyOn", 10 => "RadioRestriction",
        _ => "Other",
    }
}

fn dump(tag: &str, m: &NetworkOperatorTetheringManager) {
    let state = m.TetheringOperationalState().map(|s| s.0).unwrap_or(-1);
    let clients = m.ClientCount().unwrap_or(u32::MAX);
    let max = m.MaxClientCount().unwrap_or(u32::MAX);
    println!("[{tag}] state={state} (On=2?) clients={clients} max={max}");
    match m.GetCurrentAccessPointConfiguration() {
        Ok(cfg) => {
            let ssid = cfg.Ssid().map(|s| s.to_string()).unwrap_or_else(|e| format!("<{e}>"));
            let band = cfg.Band().map(|b| b.0).unwrap_or(-1);
            let pass = cfg.Passphrase().map(|s| s.to_string()).unwrap_or_default();
            println!("[{tag}] ssid={ssid:?} band={band} pass_len={} pass={pass:?}", pass.len());
            for (label, b) in [("2.4G", TetheringWiFiBand::TwoPointFourGigahertz),
                               ("5G", TetheringWiFiBand::FiveGigahertz),
                               ("6G", TetheringWiFiBand::SixGigahertz)] {
                match cfg.IsBandSupported(b) {
                    Ok(v) => println!("[{tag}] band {label} supported={v}"),
                    Err(e) => println!("[{tag}] band {label} probe error: {e}"),
                }
            }
        }
        Err(e) => println!("[{tag}] AP config error: {e}"),
    }
}

#[tokio::main(flavor = "current_thread")]
async fn main() {
    let mode = std::env::args().nth(1).unwrap_or_else(|| "status".into());
    let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    println!("CoInitializeEx hr={hr:?} mode={mode}");

    let m = match manager() {
        Ok(m) => m,
        Err(e) => { println!("CreateFromConnectionProfile FAILED: {e}"); return; }
    };
    println!("manager created OK");
    dump("before", &m);

    match mode.as_str() {
        "set5" => {
            match m.GetCurrentAccessPointConfiguration() {
                Ok(cfg) => {
                    if cfg.IsBandSupported(TetheringWiFiBand::FiveGigahertz).unwrap_or(false) {
                        match cfg.SetBand(TetheringWiFiBand::FiveGigahertz) {
                            Ok(()) => match m.ConfigureAccessPointAsync(&cfg) {
                                Ok(op) => match op.await {
                                    Ok(()) => println!("ConfigureAccessPointAsync OK"),
                                    Err(e) => println!("configure await FAILED: {e}"),
                                },
                                Err(e) => println!("ConfigureAccessPointAsync FAILED: {e}"),
                            },
                            Err(e) => println!("SetBand FAILED: {e}"),
                        }
                    } else {
                        println!("5G not supported, skipped");
                    }
                }
                Err(e) => println!("AP config FAILED: {e}"),
            }
            dump("after-set5", &m);
        }
        "on" => {
            match m.StartTetheringAsync() {
                Ok(op) => match op.await {
                    Ok(r) => println!("start result status={} ({}) extra={:?}",
                        r.Status().map(|s| s.0).unwrap_or(-1),
                        status_name(r.Status().map(|s| s.0).unwrap_or(-1)),
                        r.AdditionalErrorMessage().map(|s| s.to_string()).unwrap_or_default()),
                    Err(e) => println!("start await FAILED: {e}"),
                },
                Err(e) => println!("StartTetheringAsync FAILED: {e}"),
            }
            dump("after-start", &m);
            tokio::time::sleep(std::time::Duration::from_secs(15)).await;
            match m.StopTetheringAsync() {
                Ok(op) => match op.await {
                    Ok(r) => println!("stop result status={} ({})",
                        r.Status().map(|s| s.0).unwrap_or(-1),
                        status_name(r.Status().map(|s| s.0).unwrap_or(-1))),
                    Err(e) => println!("stop await FAILED: {e}"),
                },
                Err(e) => println!("StopTetheringAsync FAILED: {e}"),
            }
            dump("after-stop", &m);
        }
        "off" => {
            match m.StopTetheringAsync() {
                Ok(op) => match op.await {
                    Ok(r) => println!("stop result status={} ({}) extra={:?}",
                        r.Status().map(|s| s.0).unwrap_or(-1),
                        status_name(r.Status().map(|s| s.0).unwrap_or(-1)),
                        r.AdditionalErrorMessage().map(|s| s.to_string()).unwrap_or_default()),
                    Err(e) => println!("stop await FAILED: {e}"),
                },
                Err(e) => println!("StopTetheringAsync FAILED: {e}"),
            }
            dump("after-stop", &m);
        }
        _ => println!("(status-only run)"),
    }
}
