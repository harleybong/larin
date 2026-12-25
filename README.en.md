# Larin

Tuya smart home in Rust, with no Java of ours. Smart Life QR login, no developer account and no server in between: Larin talks straight to the Tuya cloud through the same open path Home Assistant uses.

## What it does in this phase

- Connect by scanning the QR with Smart Life, using the user code from Me, Settings, Account and security.
- See account devices with name and room, connected ones only.
- Switch boolean channels the device announces: `switch`, `switch_led` and `switch_1` to `switch_99`, multi-gang switches with every key.
- One-tap scenes running on the phone.
- Normal or Liquid glass interface, OLED black, Portuguese, English and Spanish following the system with manual override.
- Session encrypted in the device keystore. Disconnecting deletes the local session; revoke it in Smart Life to remove server access.

## Honest limits

Control goes through the Tuya cloud, so it needs internet and replies can take a few seconds. Sending a command does not confirm actuation, check the device. Brightness, colour and air conditioning only arrive once the function is confirmed from source, never by guessing command codes. The shared profile shows up as Home Assistant and may interfere with existing links. Tuya may restrict the profile or require a new authorization.

## Build

Android arm64, all Rust with Slint:

    cargo ndk -t arm64-v8a build --release --lib
    bash scripts/montar-apk.sh target/aarch64-linux-android/release/liblarin.so arm64-v8a Larin.apk

Core tests, no network:

    cargo test --lib

## Origin

Behaviour ported from CasaQR 0.2, which follows Tuya's tuya-device-sharing-sdk 0.2.15, MIT licence in `NOTICE`. No code from the proprietary Smart Life APK.
