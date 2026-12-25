# Larin

Casa inteligente Tuya en Rust, sin Java nuestro. Inicio por QR de Smart Life, sin cuenta de desarrollador y sin servidor en el medio: Larin habla directo con la nube de Tuya, por el mismo camino abierto que usa Home Assistant.

## Qué hace en esta fase

- Conectar escaneando el QR con Smart Life, con el código de usuario de Yo, Ajustes, Cuenta y seguridad.
- Ver los dispositivos de la cuenta con nombre y habitación, solo los conectados.
- Encender y apagar canales booleanos anunciados por el dispositivo: `switch`, `switch_led` y `switch_1` a `switch_99`, interruptor de varias teclas con todas las teclas.
- Escenas de un toque corriendo en el celular.
- Interfaz Normal o Liquid glass, negro OLED, portugués, inglés y español siguiendo el sistema con cambio manual.
- Sesión cifrada en el cofre del equipo. Desconectar borra la sesión local; revócala en Smart Life para quitar el acceso en el servidor.

## Límites honestos

El control pasa por la nube de Tuya, necesita internet y la respuesta puede tardar unos segundos. Enviar un comando no confirma la actuación, revisa el dispositivo. Brillo, color y aire acondicionado solo llegan cuando la función se confirme en la fuente, sin adivinar códigos de comando. El perfil compartido aparece como Home Assistant y puede interferir con vínculos existentes. Tuya puede restringir el perfil o exigir una nueva autorización.

## Construcción

Android arm64, todo en Rust con Slint:

    cargo ndk -t arm64-v8a build --release --lib
    bash scripts/montar-apk.sh target/aarch64-linux-android/release/liblarin.so arm64-v8a Larin.apk

Pruebas del núcleo, sin red:

    cargo test --lib

## Origen

Funcionamiento portado de CasaQR 0.2, que sigue el tuya-device-sharing-sdk 0.2.15 de Tuya, licencia MIT en `NOTICE`. Ningún código del APK propietario de Smart Life.
