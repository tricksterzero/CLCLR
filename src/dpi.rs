//! DPI に合わせた寸法とシステムのメトリクス（メニュー・ツールチップ・トレイ・ビューアが共用する）。

use std::ffi::c_void;

use windows::Win32::Foundation::POINT;
use windows::Win32::Graphics::Gdi::{MONITOR_DEFAULTTONEAREST, MonitorFromPoint};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI, SystemParametersInfoForDpi};
use windows::Win32::UI::WindowsAndMessaging::{NONCLIENTMETRICSW, SPI_GETNONCLIENTMETRICS};

/// 96 DPI 基準の長さを `dpi` に合わせる（四捨五入）。
pub(crate) fn scale_for_dpi(v: i32, dpi: u32) -> i32 {
    ((i64::from(v) * i64::from(dpi) + 48) / 96) as i32
}

/// 画面上の点があるモニターの DPI（取れなければ 96）。プロセスは PerMonitorV2 なので、
/// メニューやツールチップを出す位置のモニターに合わせて大きさを決める。
pub(crate) fn dpi_at_point(x: i32, y: i32) -> u32 {
    unsafe {
        let monitor = MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST);
        let (mut dx, mut dy) = (0u32, 0u32);
        match GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dx, &mut dy) {
            Ok(()) if dx > 0 => dx,
            _ => 96,
        }
    }
}

/// `dpi` に合わせたシステムのメトリクス（メニュー・ステータスバー・メッセージのフォントなど）。読めなければ None。
pub(crate) fn nonclient_metrics(dpi: u32) -> Option<NONCLIENTMETRICSW> {
    let mut ncm = NONCLIENTMETRICSW { cbSize: std::mem::size_of::<NONCLIENTMETRICSW>() as u32, ..Default::default() };
    let ok = unsafe {
        SystemParametersInfoForDpi(
            SPI_GETNONCLIENTMETRICS.0,
            ncm.cbSize,
            Some((&mut ncm as *mut NONCLIENTMETRICSW).cast::<c_void>()),
            0,
            dpi,
        )
    }
    .is_ok();
    ok.then_some(ncm)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scale_for_dpi_rounds_to_nearest_pixel() {
        assert_eq!(scale_for_dpi(6, 96), 6);
        assert_eq!(scale_for_dpi(6, 120), 8); // 125%: 7.5 → 8
        assert_eq!(scale_for_dpi(6, 144), 9); // 150%
        assert_eq!(scale_for_dpi(480, 192), 960); // 200%
        assert_eq!(scale_for_dpi(4, 168), 7); // 175%
    }
}
