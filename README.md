# Larin

Casa inteligente Tuya em Rust, sem Java nosso. Login por QR do Smart Life, sem conta de desenvolvedor e sem servidor no meio: o Larin fala direto com a nuvem da Tuya, pelo mesmo caminho aberto que o Home Assistant usa.

## O que faz

- Conectar escaneando o QR com o Smart Life, com o código de usuário de Eu, Configurações, Conta e segurança.
- Ver os aparelhos da conta com nome e cômodo, só os conectados.
- Ligar e desligar canais booleanos anunciados pelo aparelho: `switch`, `switch_led`, `switch_1` a `switch_99` e backlight, interruptor de várias teclas com todas as teclas e botões por canal no cartão.
- Nome da casa e cômodos vindos da nuvem, lista guardada para abrir na hora.
- Atualização verificada no GitHub, em Ajustes.
- Cenas de um toque rodando no celular.
- Interface Normal ou Liquid glass, preto OLED, português, inglês e espanhol seguindo o sistema com troca manual.
- Sessão cifrada no cofre do aparelho. Desconectar apaga a sessão local; revogue pelo Smart Life para remover o acesso no servidor.

## Limites honestos

O controle passa pela nuvem da Tuya, então precisa de internet e a resposta pode levar alguns segundos. Envio de comando não confirma atuação, confira o aparelho. Brilho, cor e ar-condicionado só entram quando a função for confirmada na fonte, sem chutar código de comando. O perfil compartilhado aparece como Home Assistant e pode interferir em vínculos existentes. A Tuya pode restringir o perfil ou exigir nova autorização.

## Construção

Android arm64, tudo em Rust com Slint:

    cargo ndk -t arm64-v8a build --release --lib
    bash scripts/montar-apk.sh target/aarch64-linux-android/release/liblarin.so arm64-v8a Larin.apk

Testes do núcleo, sem rede:

    cargo test --lib

## Origem

Funcionamento portado do CasaQR 0.2, que segue o tuya-device-sharing-sdk 0.2.15 da Tuya, licença MIT em `NOTICE`. Nenhum código do APK proprietário do Smart Life.
