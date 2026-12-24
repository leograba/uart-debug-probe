//! Only the native USB Serial/JTAG downloader is eligible. Never reset a
//! generic USB-to-UART bridge to determine what might be connected to it.
use crate::{Recovery, select_recovery};
use anyhow::{Context, Result, ensure};
use espflash::{
    connection::{Connection, ResetAfterOperation, ResetBeforeOperation},
    flasher::{FlashSize, Flasher},
    target::{Chip, DefaultProgressCallback},
};
use std::time::Duration;

pub(super) fn write(v: &Recovery, id: &str, bytes: &[u8]) -> Result<()> {
    let path = v.root.to_str().context("invalid USB path")?;
    let info = serialport::available_ports()?
        .into_iter()
        .find_map(|p| {
            let serialport::SerialPortType::UsbPort(info) = p.port_type else {
                return None;
            };
            (p.port_name == path
                && (info.vid, info.pid) == (0x303a, 0x1001)
                && info
                    .serial_number
                    .as_ref()
                    .is_some_and(|s| s.replace(':', "").eq_ignore_ascii_case(id)))
            .then_some(info)
        })
        .context("native recovery device disappeared")?;
    ensure!(
        &select_recovery(&v.location)? == v,
        "recovery device changed"
    );
    let port = serialport::new(path, 115200)
        .timeout(Duration::from_secs(3))
        .dtr_on_open(false)
        .open_native()?;
    ensure!(
        &select_recovery(&v.location)? == v,
        "recovery location changed"
    );
    let conn = Connection::new(
        port,
        info,
        ResetAfterOperation::NoResetNoStub,
        ResetBeforeOperation::NoReset,
        115200,
    );
    let mut flasher = Flasher::connect(conn, true, true, false, Some(Chip::Esp32s3), None)?;
    let device = flasher.device_info()?;
    ensure!(
        device.chip == Chip::Esp32s3
            && device.flash_size == FlashSize::_16Mb
            && device
                .mac_address
                .is_some_and(|mac| mac.replace(':', "").eq_ignore_ascii_case(id)),
        "expected the selected 16 MiB ESP32-S3"
    );
    flasher.write_bin_to_flash(0, bytes, &mut DefaultProgressCallback)?;
    // The automatic watchdog policy skips software-forced ROM entry.
    // Explicitly reset the verified S3 after completing the stub write.
    Chip::Esp32s3.rtc_wdt_reset(flasher.connection())?;
    Ok(())
}
