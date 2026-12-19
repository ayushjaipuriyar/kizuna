import AVFoundation
import Flutter
import UIKit

public class SwiftKizunaPlugin: NSObject, FlutterPlugin, FlutterStreamHandler {
  private var eventSink: FlutterEventSink?

  public static func register(with registrar: FlutterPluginRegistrar) {
    let channel = FlutterMethodChannel(name: "kizuna/hotspot", binaryMessenger: registrar.messenger())
    let companion = FlutterMethodChannel(name: "kizuna/companion", binaryMessenger: registrar.messenger())
    let events = FlutterEventChannel(name: "kizuna/companion/events", binaryMessenger: registrar.messenger())
    let instance = SwiftKizunaPlugin()
    registrar.addMethodCallDelegate(instance, channel: channel)
    registrar.addMethodCallDelegate(instance, channel: companion)
    events.setStreamHandler(instance)
  }

  // ---- Event channel: audio interruptions (e.g. a call starting) ----

  public func onListen(withArguments arguments: Any?, eventSink events: @escaping FlutterEventSink) -> FlutterError? {
    eventSink = events
    NotificationCenter.default.addObserver(
      self,
      selector: #selector(handleInterruption(_:)),
      name: AVAudioSession.interruptionNotification,
      object: nil
    )
    return nil
  }

  public func onCancel(withArguments arguments: Any?) -> FlutterError? {
    eventSink = nil
    NotificationCenter.default.removeObserver(self)
    return nil
  }

  @objc private func handleInterruption(_ notification: Notification) {
    guard let info = notification.userInfo,
          let typeValue = info[AVAudioSessionInterruptionTypeKey] as? UInt,
          let type = AVAudioSession.InterruptionType(rawValue: typeValue) else { return }
    eventSink?([
      "type": "audio_interruption",
      "title": type == .began ? "began" : "ended",
      "text": "Audio session interrupted",
    ])
  }

  // ---- Method channels ----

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
    case "companionPermissionStatus":
      // iOS has no notification-listener access.
      result(false)
    case "companionOpenSettings":
      result(FlutterError(code: "NOT_AVAILABLE", message: "No companion settings on iOS", details: nil))
    case "mediaStatus":
      // Other apps' media sessions are not readable on iOS.
      result([])
    case "mediaControl":
      result(FlutterError(code: "NOT_AVAILABLE", message: "iOS cannot control other apps' media", details: nil))
    case "volumeGet":
      let volume = (AVAudioSession.sharedInstance().outputVolume * 100).rounded()
      result(Int(volume))
    case "volumeSet", "muteSet":
      result(FlutterError(code: "NOT_AVAILABLE", message: "iOS does not allow programmatic volume or mute", details: nil))
    case "muteGet":
      result(false)
    case "batteryStatus":
      UIDevice.current.isBatteryMonitoringEnabled = true
      let level = UIDevice.current.batteryLevel
      result([
        "percent": level >= 0 ? Int((level * 100).rounded()) : -1,
        "charging": UIDevice.current.batteryState == .charging || UIDevice.current.batteryState == .full,
      ])
    case "locationGet":
      result(FlutterError(code: "NOT_IMPLEMENTED", message: "Location is not wired up on iOS yet", details: nil))
    default:
      result(FlutterMethodNotImplemented)
    }
  }
}
