import AVFoundation
#if os(iOS)
import Flutter
#else
import FlutterMacOS
#endif

/// Sound for Elysium games: `tone` plays a square wave, faded over 5 ms.
public class ElysiumGamePlugin: NSObject, FlutterPlugin {
  private let engine = AVAudioEngine()
  private let format = AVAudioFormat(standardFormatWithSampleRate: 44100, channels: 1)!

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
    guard call.method == "tone", let a = call.arguments as? [String: Any] else {
      result(FlutterMethodNotImplemented)
      return
    }
    let freq = (a["freq"] as? NSNumber)?.doubleValue ?? 440
    let secs = (a["secs"] as? NSNumber)?.doubleValue ?? 0.1
    let volume = (a["volume"] as? NSNumber)?.doubleValue ?? 0.3
    play(freq: freq, secs: secs, volume: volume)
    result(nil)
  }

  private func play(freq: Double, secs: Double, volume: Double) {
    let rate = format.sampleRate
    let n = Int(max(1, secs * rate))
    guard let buffer = AVAudioPCMBuffer(pcmFormat: format, frameCapacity: AVAudioFrameCount(n)) else { return }
    buffer.frameLength = AVAudioFrameCount(n)
    let data = buffer.floatChannelData![0]
    let fade = rate * 0.005
    for i in 0..<n {
      let env = min(1, min(Double(i) / fade, Double(n - i) / fade))
      let phase = (Double(i) * freq / rate).truncatingRemainder(dividingBy: 1)
      data[i] = Float((phase < 0.5 ? 1 : -1) * volume * 0.5 * env)
    }
    let player = AVAudioPlayerNode()
    engine.attach(player)
    engine.connect(player, to: engine.mainMixerNode, format: format)
    if !engine.isRunning {
      do { try engine.start() } catch { return }
    }
    player.scheduleBuffer(buffer) { [weak self] in
      DispatchQueue.main.async { self?.engine.detach(player) }
    }
    player.play()
  }
}
