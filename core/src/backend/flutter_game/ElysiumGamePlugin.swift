import AVFoundation
#if os(iOS)
import Flutter
import UIKit
#else
import FlutterMacOS
import AppKit
#endif

/// Sound for Elysium games: `load` keeps a sound's samples under an id,
/// `play` plays it once. The Dart side makes the samples (tones and WAV
/// files), so every platform plays the same ones. Also `share` {name,
/// bytes}: the share sheet with that file (iOS), and `copyPicture` {bytes}:
/// a PNG on the clipboard.
public class ElysiumGamePlugin: NSObject, FlutterPlugin {
  private let engine = AVAudioEngine()
  private var clips: [String: AVAudioPCMBuffer] = [:]

  public static func register(with registrar: FlutterPluginRegistrar) {
    #if os(iOS)
    let messenger = registrar.messenger()
    #else
    let messenger = registrar.messenger
    #endif
    let channel = FlutterMethodChannel(name: "elysium/game", binaryMessenger: messenger)
    registrar.addMethodCallDelegate(ElysiumGamePlugin(), channel: channel)
  }

  public func handle(_ call: FlutterMethodCall, result: @escaping FlutterResult) {
    let a = call.arguments as? [String: Any] ?? [:]
    switch call.method {
    case "load":
      guard let id = a["id"] as? String, let data = a["samples"] as? FlutterStandardTypedData else {
        result(FlutterError(code: "args", message: "no id or samples", details: nil))
        return
      }
      let rate = (a["rate"] as? NSNumber)?.doubleValue ?? 48000
      let count = data.data.count / 4
      if count > 0, let format = AVAudioFormat(standardFormatWithSampleRate: rate, channels: 1),
         let buffer = AVAudioPCMBuffer(pcmFormat: format, frameCapacity: AVAudioFrameCount(count)) {
        buffer.frameLength = AVAudioFrameCount(count)
        data.data.withUnsafeBytes { raw in
          let floats = raw.bindMemory(to: Float.self)
          buffer.floatChannelData![0].update(from: floats.baseAddress!, count: count)
        }
        clips[id] = buffer
      }
      result(nil)
    case "play":
      if let id = a["id"] as? String, let buffer = clips[id] {
        play(buffer, volume: (a["volume"] as? NSNumber)?.floatValue ?? 1)
      }
      result(nil)
    case "share":
      #if os(iOS)
      if let name = a["name"] as? String, let data = (a["bytes"] as? FlutterStandardTypedData)?.data {
        let url = FileManager.default.temporaryDirectory.appendingPathComponent(name)
        if (try? data.write(to: url)) != nil {
          let scene = UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }.first
          if var top = scene?.windows.first(where: { $0.isKeyWindow })?.rootViewController ?? scene?.windows.first?.rootViewController {
            while let shown = top.presentedViewController { top = shown }
            let sheet = UIActivityViewController(activityItems: [url], applicationActivities: nil)
            // On an iPad the sheet points at the middle of the screen.
            sheet.popoverPresentationController?.sourceView = top.view
            sheet.popoverPresentationController?.sourceRect = CGRect(x: top.view.bounds.midX, y: top.view.bounds.midY, width: 0, height: 0)
            sheet.popoverPresentationController?.permittedArrowDirections = []
            top.present(sheet, animated: true)
          }
        }
      }
      #endif
      result(nil)
    case "copyPicture":
      guard let data = (a["bytes"] as? FlutterStandardTypedData)?.data else {
        result(false)
        return
      }
      #if os(iOS)
      UIPasteboard.general.setData(data, forPasteboardType: "public.png")
      #else
      NSPasteboard.general.clearContents()
      NSPasteboard.general.setData(data, forType: .png)
      #endif
      result(true)
    default:
      result(FlutterMethodNotImplemented)
    }
  }

  private func play(_ buffer: AVAudioPCMBuffer, volume: Float) {
    let player = AVAudioPlayerNode()
    engine.attach(player)
    engine.connect(player, to: engine.mainMixerNode, format: buffer.format)
    if !engine.isRunning {
      do { try engine.start() } catch { return }
    }
    player.volume = volume
    player.scheduleBuffer(buffer) { [weak self] in
      DispatchQueue.main.async { self?.engine.detach(player) }
    }
    player.play()
  }
}
