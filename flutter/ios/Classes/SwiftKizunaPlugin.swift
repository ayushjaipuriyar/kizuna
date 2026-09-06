import Flutter
import UIKit

public class SwiftKizunaPlugin: NSObject, FlutterPlugin {
  public static func register(with registrar: FlutterPluginRegistrar) {
    let channel = FlutterMethodChannel(name: "kizuna/hotspot", binaryMessenger: registrar.messenger())
    let instance = SwiftKizunaPlugin()
    registrar.addMethodCallDelegate(instance, channel: channel)
  }

  public func handle(_ call: FlutterMethodCall, result: @escaping FlutterResult) {
    switch call.method {
    case "hotspotEnable":
      // iOS does not allow programmatic hotspot. Open Settings > Personal Hotspot.
      if let url = URL(string: "App-Prefs:root=INTERNET_TETHERING"), UIApplication.shared.canOpenURL(url) {
        if #available(iOS 10.0, *) {
          UIApplication.shared.open(url, options: [:]) { _ in
            result(FlutterError(code: "NOT_AVAILABLE",
              message: "iOS requires manual Personal Hotspot enable in Settings > Personal Hotspot. Settings opened.",
              details: nil))
          }
        } else {
          result(FlutterError(code: "NOT_AVAILABLE", message: "Open Settings > Personal Hotspot manually", details: nil))
        }
      } else {
        result(FlutterError(code: "NOT_AVAILABLE",
          message: "iOS requires manual enable: Settings > Personal Hotspot", details: nil))
      }
    case "hotspotDisable":
      result(FlutterError(code: "NOT_AVAILABLE", message: "Disable Personal Hotspot manually in Settings", details: nil))
    case "hotspotStatus":
      // We can't query Personal Hotspot state without entitlement; return disabled
      result(["state": "disabled", "backend": "ios-settings"])
    default:
      result(FlutterMethodNotImplemented)
    }
  }
}
