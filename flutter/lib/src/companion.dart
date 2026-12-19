/// Phone companion API for Kizuna.
///
/// Exposes the phone-side integrations that the desktop can react to:
/// notification and call events, media sessions, volume/mute, battery and
/// location. Backed by the native plugin channels (`kizuna/companion` and
/// `kizuna/companion/events`).
///
/// Platform support:
/// - Android: notifications/calls (notification access), media control,
///   volume/mute, battery, last-known location.
/// - iOS: battery and audio-interruption events only (Apple blocks the rest).
library;

import 'dart:async';

import 'package:flutter/services.dart';

enum CompanionEventType { notification, call, notificationRemoved, audioInterruption }

/// One event from the phone.
class CompanionEvent {
  final CompanionEventType type;
  final String? packageName;
  final String? title;
  final String? text;
  final String? category;
  final int? time;
  final bool ongoing;

  CompanionEvent({
    required this.type,
    this.packageName,
    this.title,
    this.text,
    this.category,
    this.time,
    this.ongoing = false,
  });

  factory CompanionEvent.fromJson(Map<dynamic, dynamic> json) {
    final rawType = json['type'] as String? ?? 'notification';
    final type = switch (rawType) {
      'call' => CompanionEventType.call,
      'notification_removed' => CompanionEventType.notificationRemoved,
      'audio_interruption' => CompanionEventType.audioInterruption,
      _ => CompanionEventType.notification,
    };
    return CompanionEvent(
      type: type,
      packageName: json['package'] as String?,
      title: json['title'] as String?,
      text: json['text'] as String?,
      category: json['category'] as String?,
      time: json['time'] as int?,
      ongoing: json['ongoing'] as bool? ?? false,
    );
  }

  /// Whether this looks like a verification code we could copy.
  /// (Rust's analytics-free helper: simple 4-8 digit run in the text.)
  String? get verificationCode {
    final source = '$title $text';
    final match = RegExp(r'\b(\d{4,8})\b').firstMatch(source);
    return match?.group(1);
  }

  @override
  String toString() => 'CompanionEvent($type, $title: $text)';
}

/// A media session active on the phone.
class MediaSessionInfo {
  final String packageName;
  final String? title;
  final String? artist;
  final bool playing;

  MediaSessionInfo({
    required this.packageName,
    this.title,
    this.artist,
    this.playing = false,
  });

  factory MediaSessionInfo.fromJson(Map<dynamic, dynamic> json) => MediaSessionInfo(
        packageName: json['package'] as String? ?? '',
        title: json['title'] as String?,
        artist: json['artist'] as String?,
        playing: json['playing'] as bool? ?? false,
      );

  @override
  String toString() => 'MediaSessionInfo($packageName, $title - $artist, playing: $playing)';
}

/// Battery snapshot of the phone.
class CompanionBattery {
  final int percent;
  final bool charging;

  CompanionBattery({required this.percent, required this.charging});

  factory CompanionBattery.fromJson(Map<dynamic, dynamic> json) => CompanionBattery(
        percent: json['percent'] as int? ?? -1,
        charging: json['charging'] as bool? ?? false,
      );
}

/// Phone companion API.
class CompanionApi {
  static const MethodChannel _channel = MethodChannel('kizuna/companion');
  static const EventChannel _events = EventChannel('kizuna/companion/events');

  /// Notification and call events from the phone.
  Stream<CompanionEvent> events() =>
      _events.receiveBroadcastStream().map((e) => CompanionEvent.fromJson(e as Map));

  /// Whether notification access has been granted (Android).
  Future<bool> hasNotificationAccess() async =>
      await _channel.invokeMethod<bool>('companionPermissionStatus') ?? false;

  /// Opens the notification-access settings screen (Android).
  Future<void> openNotificationSettings() =>
      _channel.invokeMethod('companionOpenSettings');

  /// Active media sessions on the phone.
  Future<List<MediaSessionInfo>> mediaSessions() async {
    final raw = await _channel.invokeMethod<List>('mediaStatus') ?? const [];
    return raw.map((e) => MediaSessionInfo.fromJson(e as Map)).toList();
  }

  /// Control the phone's media: play, pause, next or previous.
  Future<bool> mediaControl(String action) async =>
      await _channel.invokeMethod<bool>('mediaControl', {'action': action}) ?? false;

  /// Music-stream volume, 0-100.
  Future<int> volume() async => await _channel.invokeMethod<int>('volumeGet') ?? 0;

  Future<void> setVolume(int percent) =>
      _channel.invokeMethod('volumeSet', {'percent': percent.clamp(0, 100)});

  Future<bool> isMuted() async => await _channel.invokeMethod<bool>('muteGet') ?? false;

  Future<void> setMuted(bool muted) =>
      _channel.invokeMethod('muteSet', {'muted': muted});

  /// Phone battery.
  Future<CompanionBattery> battery() async {
    final raw = await _channel.invokeMethod<Map>('batteryStatus') ?? const {};
    return CompanionBattery.fromJson(raw);
  }

  /// Last known location, if the platform and permissions allow it.
  Future<Map<String, double>?> location() async {
    final raw = await _channel.invokeMethod<Map>('locationGet');
    if (raw == null) return null;
    return raw.map((k, v) => MapEntry(k.toString(), (v as num).toDouble()));
  }

  /// Pause the phone's media while a call rings, resume afterwards.
  /// Returns the number of sessions paused.
  Future<int> pauseMediaForCall() async {
    final sessions = await mediaSessions();
    final playing = sessions.where((s) => s.playing).length;
    if (playing > 0) {
      await mediaControl('pause');
    }
    return playing;
  }

  Future<void> resumeMediaAfterCall() => mediaControl('play');
}
