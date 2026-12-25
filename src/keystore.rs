//! AndroidKeyStore chamado do Rust via JNI, sem arquivo Java nosso.
//!
//! Mesma proteção do CasaQR: chave AES no Keystore do aparelho,
//! AES-GCM com IV de 12 bytes, guardado como base64(IV) colado em
//! base64(cifrado). A chave nunca sai do Keystore.

use crate::cloud::{Error, Result};
use base64::{engine::general_purpose::STANDARD as B64, Engine};
use jni::objects::{JObject, JString, JValue};
use jni::sys::jobject;
use jni::JNIEnv;
use std::sync::atomic::Ordering;

const ALIAS: &str = "larin-session";

fn fail<T>(msg: &str) -> Result<T> {
    Err(Error::Fail(msg.to_string()))
}

fn with_env<R>(f: impl FnOnce(&mut JNIEnv) -> Result<R>) -> Result<R> {
    let vm_ptr = crate::store::ANDROID_VM.load(Ordering::SeqCst);
    if vm_ptr == 0 {
        return fail("Keystore indisponível");
    }
    let vm = unsafe { jni::JavaVM::from_raw(vm_ptr as *mut _) }
        .map_err(|_| Error::Fail("Keystore indisponível".into()))?;
    let mut env = vm
        .attach_current_thread()
        .map_err(|_| Error::Fail("Keystore indisponível".into()))?;
    let out = f(&mut env);
    if env.exception_check().unwrap_or(false) {
        let _ = env.exception_clear();
        return fail("Falha no cofre do aparelho");
    }
    out
}

fn jstring<'a>(env: &mut JNIEnv<'a>, s: &str) -> Result<JObject<'a>> {
    let js = env.new_string(s).map_err(|_| Error::Fail("cofre".into()))?;
    Ok(JObject::from(js))
}

fn string_array<'a>(env: &mut JNIEnv<'a>, items: &[&str]) -> Result<JObject<'a>> {
    let class = env
        .find_class("java/lang/String")
        .map_err(|_| Error::Fail("cofre".into()))?;
    let empty = jstring(env, "")?;
    let array = env
        .new_object_array(items.len() as i32, &class, &empty)
        .map_err(|_| Error::Fail("cofre".into()))?;
    for (i, item) in items.iter().enumerate() {
        let value = jstring(env, item)?;
        env.set_object_array_element(&array, i as i32, &value)
            .map_err(|_| Error::Fail("cofre".into()))?;
    }
    Ok(JObject::from(array))
}

fn call<'a>(
    env: &mut JNIEnv<'a>,
    obj: &JObject<'a>,
    name: &str,
    sig: &str,
    args: &[JValue<'a, '_>],
) -> Result<JObject<'a>> {
    env.call_method(obj, name, sig, args)
        .and_then(|v| v.l())
        .map_err(|_| Error::Fail("Falha no cofre do aparelho".into()))
}

fn call_static<'a>(
    env: &mut JNIEnv<'a>,
    class: &str,
    name: &str,
    sig: &str,
    args: &[JValue<'a, '_>],
) -> Result<JObject<'a>> {
    env.call_static_method(class, name, sig, args)
        .and_then(|v| v.l())
        .map_err(|_| Error::Fail("Falha no cofre do aparelho".into()))
}

/// Abre o Keystore e devolve a chave, gerando na primeira vez.
fn secret_key<'a>(env: &mut JNIEnv<'a>, create: bool) -> Result<JObject<'a>> {
    let store_name = jstring(env, "AndroidKeyStore")?;
    let ks = call_static(
        env,
        "java/security/KeyStore",
        "getInstance",
        "(Ljava/lang/String;)Ljava/security/KeyStore;",
        &[JValue::Object(&store_name)],
    )?;
    let null_obj = JObject::null();
    env.call_method(
        &ks,
        "load",
        "(Ljava/security/KeyStore$LoadStoreParameter;)V",
        &[JValue::Object(&null_obj)],
    )
    .map_err(|_| Error::Fail("Falha no cofre do aparelho".into()))?;
    let alias = jstring(env, ALIAS)?;
    let exists = env
        .call_method(
            &ks,
            "containsAlias",
            "(Ljava/lang/String;)Z",
            &[JValue::Object(&alias)],
        )
        .and_then(|v| v.z())
        .map_err(|_| Error::Fail("Falha no cofre do aparelho".into()))?;
    if !exists {
        if !create {
            return fail("Sessão não encontrada no cofre");
        }
        // KeyGenParameterSpec.Builder(alias, PURPOSE_ENCRYPT|DECRYPT=3)
        let builder_class = env
            .find_class("android/security/keystore/KeyGenParameterSpec$Builder")
            .map_err(|_| Error::Fail("cofre".into()))?;
        let alias2 = jstring(env, ALIAS)?;
        let builder = env
            .new_object(
                &builder_class,
                "(Ljava/lang/String;I)V",
                &[JValue::Object(&alias2), JValue::Int(3)],
            )
            .map_err(|_| Error::Fail("Falha no cofre do aparelho".into()))?;
        let modes = string_array(env, &["GCM"])?;
        let builder = call(
            env,
            &builder,
            "setBlockModes",
            "([Ljava/lang/String;)Landroid/security/keystore/KeyGenParameterSpec$Builder;",
            &[JValue::Object(&modes)],
        )?;
        let paddings = string_array(env, &["NoPadding"])?;
        let builder = call(
            env,
            &builder,
            "setEncryptionPaddings",
            "([Ljava/lang/String;)Landroid/security/keystore/KeyGenParameterSpec$Builder;",
            &[JValue::Object(&paddings)],
        )?;
        let spec = call(
            env,
            &builder,
            "build",
            "()Landroid/security/keystore/KeyGenParameterSpec;",
            &[],
        )?;
        let aes = jstring(env, "AES")?;
        let provider = jstring(env, "AndroidKeyStore")?;
        let generator = call_static(
            env,
            "javax/crypto/KeyGenerator",
            "getInstance",
            "(Ljava/lang/String;Ljava/lang/String;)Ljavax/crypto/KeyGenerator;",
            &[JValue::Object(&aes), JValue::Object(&provider)],
        )?;
        env.call_method(
            &generator,
            "init",
            "(Ljava/security/spec/AlgorithmParameterSpec;)V",
            &[JValue::Object(&spec)],
        )
        .map_err(|_| Error::Fail("Falha no cofre do aparelho".into()))?;
        call(
            env,
            &generator,
            "generateKey",
            "()Ljavax/crypto/SecretKey;",
            &[],
        )?;
    }
    let alias = jstring(env, ALIAS)?;
    let null_obj = JObject::null();
    call(
        env,
        &ks,
        "getKey",
        "(Ljava/lang/String;[C)Ljava/security/Key;",
        &[JValue::Object(&alias), JValue::Object(&null_obj)],
    )
}

fn cipher<'a>(env: &mut JNIEnv<'a>) -> Result<JObject<'a>> {
    let name = jstring(env, "AES/GCM/NoPadding")?;
    call_static(
        env,
        "javax/crypto/Cipher",
        "getInstance",
        "(Ljava/lang/String;)Ljavax/crypto/Cipher;",
        &[JValue::Object(&name)],
    )
}

pub fn encrypt(plain: &str) -> Result<String> {
    with_env(|env| {
        let key = secret_key(env, true)?;
        let cipher = cipher(env)?;
        env.call_method(
            &cipher,
            "init",
            "(ILjava/security/Key;)V",
            &[JValue::Int(1), JValue::Object(&key)],
        )
        .map_err(|_| Error::Fail("Falha no cofre do aparelho".into()))?;
        let iv_obj = call(env, &cipher, "getIV", "()[B", &[])?;
        let iv = env
            .convert_byte_array(&jni::objects::JByteArray::from(iv_obj))
            .map_err(|_| Error::Fail("cofre".into()))?;
        if iv.len() != 12 {
            return fail("Falha no cofre do aparelho");
        }
        let input = env
            .byte_array_from_slice(plain.as_bytes())
            .map_err(|_| Error::Fail("cofre".into()))?;
        let out_obj = call(
            env,
            &cipher,
            "doFinal",
            "([B)[B",
            &[JValue::Object(&JObject::from(input))],
        )?;
        let out = env
            .convert_byte_array(&jni::objects::JByteArray::from(out_obj))
            .map_err(|_| Error::Fail("cofre".into()))?;
        Ok(format!("{}{}", B64.encode(&iv), B64.encode(&out)))
    })
}

pub fn decrypt(sealed: &str) -> Result<String> {
    let buf = B64
        .decode(sealed)
        .map_err(|_| Error::Fail("Sessão guardada inválida".into()))?;
    if buf.len() <= 12 {
        return fail("Sessão guardada inválida");
    }
    let (iv, cipher_text) = buf.split_at(12);
    let iv = iv.to_vec();
    let cipher_text = cipher_text.to_vec();
    with_env(|env| {
        let key = secret_key(env, false)?;
        let cipher = cipher(env)?;
        let spec_class = env
            .find_class("javax/crypto/spec/GCMParameterSpec")
            .map_err(|_| Error::Fail("cofre".into()))?;
        let iv_array = env
            .byte_array_from_slice(&iv)
            .map_err(|_| Error::Fail("cofre".into()))?;
        let spec = env
            .new_object(
                &spec_class,
                "(I[B)V",
                &[JValue::Int(128), JValue::Object(&JObject::from(iv_array))],
            )
            .map_err(|_| Error::Fail("Falha no cofre do aparelho".into()))?;
        env.call_method(
            &cipher,
            "init",
            "(ILjava/security/Key;Ljava/security/spec/AlgorithmParameterSpec;)V",
            &[JValue::Int(2), JValue::Object(&key), JValue::Object(&spec)],
        )
        .map_err(|_| Error::Fail("Falha no cofre do aparelho".into()))?;
        let input = env
            .byte_array_from_slice(&cipher_text)
            .map_err(|_| Error::Fail("cofre".into()))?;
        let out_obj = call(
            env,
            &cipher,
            "doFinal",
            "([B)[B",
            &[JValue::Object(&JObject::from(input))],
        )?;
        let out = env
            .convert_byte_array(&jni::objects::JByteArray::from(out_obj))
            .map_err(|_| Error::Fail("cofre".into()))?;
        String::from_utf8(out).map_err(|_| Error::Fail("Sessão guardada inválida".into()))
    })
}

pub fn delete_key() {
    let _ = with_env(|env| {
        let store_name = jstring(env, "AndroidKeyStore")?;
        let ks = call_static(
            env,
            "java/security/KeyStore",
            "getInstance",
            "(Ljava/lang/String;)Ljava/security/KeyStore;",
            &[JValue::Object(&store_name)],
        )?;
        let null_obj = JObject::null();
        env.call_method(
            &ks,
            "load",
            "(Ljava/security/KeyStore$LoadStoreParameter;)V",
            &[JValue::Object(&null_obj)],
        )
        .map_err(|_| Error::Fail("cofre".into()))?;
        let alias = jstring(env, ALIAS)?;
        env.call_method(
            &ks,
            "deleteEntry",
            "(Ljava/lang/String;)V",
            &[JValue::Object(&alias)],
        )
        .map_err(|_| Error::Fail("cofre".into()))?;
        Ok(())
    });
}

/// Idioma do sistema via Locale, para seguir o aparelho sem Java nosso.
pub fn system_language() -> Option<String> {
    with_env(|env| {
        let locale = call_static(
            env,
            "java/util/Locale",
            "getDefault",
            "()Ljava/util/Locale;",
            &[],
        )?;
        let lang_obj = call(env, &locale, "getLanguage", "()Ljava/lang/String;", &[])?;
        let lang: String = env
            .get_string(&JString::from(lang_obj))
            .map_err(|_| Error::Fail("locale".into()))?
            .into();
        Ok(lang)
    })
    .ok()
}

/// Aba pedida pelo atalho do launcher, intent larin://tab/N.
pub fn initial_tab() -> Option<i32> {
    let activity_ptr = crate::store::ANDROID_ACTIVITY.load(Ordering::SeqCst);
    if activity_ptr == 0 {
        return None;
    }
    with_env(|env| {
        let activity = unsafe { JObject::from_raw(activity_ptr as jobject) };
        let intent = call(
            env,
            &activity,
            "getIntent",
            "()Landroid/content/Intent;",
            &[],
        )?;
        if intent.is_null() {
            return fail("sem intent");
        }
        let data = call(env, &intent, "getData", "()Landroid/net/Uri;", &[])?;
        if data.is_null() {
            return fail("sem data");
        }
        let text_obj = call(env, &data, "toString", "()Ljava/lang/String;", &[])?;
        let text: String = env
            .get_string(&JString::from(text_obj))
            .map_err(|_| Error::Fail("intent".into()))?
            .into();
        let n: i32 = text
            .strip_prefix("larin://tab/")
            .and_then(|s| s.parse().ok())
            .ok_or_else(|| Error::Fail("intent".into()))?;
        Ok(n)
    })
    .ok()
}

/// Salva o PNG do QR na galeria, em Imagens/Larin, via MediaStore
/// chamado do Rust. É o caminho de autorizar com um só aparelho:
/// gera aqui, abre a imagem na galeria e lê com o Smart Life.
/// O QR é privado e a tela manda apagar depois do uso.
pub fn save_png_to_gallery(bytes: &[u8], filename: &str) -> Result<()> {
    let activity_ptr = crate::store::ANDROID_ACTIVITY.load(Ordering::SeqCst);
    if activity_ptr == 0 {
        return fail("Galeria indisponível");
    }
    let bytes = bytes.to_vec();
    let filename = filename.to_string();
    with_env(|env| {
        let activity = unsafe { JObject::from_raw(activity_ptr as jobject) };
        let resolver = call(
            env,
            &activity,
            "getContentResolver",
            "()Landroid/content/ContentResolver;",
            &[],
        )?;
        // ContentValues com nome, tipo e pasta relativa.
        let values_class = env
            .find_class("android/content/ContentValues")
            .map_err(|_| Error::Fail("galeria".into()))?;
        let values = env
            .new_object(&values_class, "()V", &[])
            .map_err(|_| Error::Fail("Falha ao salvar na galeria".into()))?;
        let put_string = |env: &mut JNIEnv, key: &str, value: &str| -> Result<()> {
            let k = jstring(env, key)?;
            let v = jstring(env, value)?;
            env.call_method(
                &values,
                "put",
                "(Ljava/lang/String;Ljava/lang/String;)V",
                &[JValue::Object(&k), JValue::Object(&v)],
            )
            .map_err(|_| Error::Fail("Falha ao salvar na galeria".into()))?;
            Ok(())
        };
        put_string(env, "_display_name", &filename)?;
        put_string(env, "mime_type", "image/png")?;
        // RELATIVE_PATH existe do Android 10 em diante; abaixo dele
        // a galeria aceita o insert sem pasta relativa.
        let sdk = env
            .get_static_field("android/os/Build$VERSION", "SDK_INT", "I")
            .and_then(|v| v.i())
            .unwrap_or(0);
        if sdk >= 29 {
            put_string(env, "relative_path", "Pictures/Larin")?;
            let k = jstring(env, "is_pending")?;
            let pending = call_static(
                env,
                "java/lang/Integer",
                "valueOf",
                "(I)Ljava/lang/Integer;",
                &[JValue::Int(1)],
            )?;
            env.call_method(
                &values,
                "put",
                "(Ljava/lang/String;Ljava/lang/Integer;)V",
                &[JValue::Object(&k), JValue::Object(&pending)],
            )
            .map_err(|_| Error::Fail("Falha ao salvar na galeria".into()))?;
        }
        let uri = env
            .get_static_field(
                "android/provider/MediaStore$Images$Media",
                "EXTERNAL_CONTENT_URI",
                "Landroid/net/Uri;",
            )
            .and_then(|v| v.l())
            .map_err(|_| Error::Fail("Falha ao salvar na galeria".into()))?;
        let item = call(
            env,
            &resolver,
            "insert",
            "(Landroid/net/Uri;Landroid/content/ContentValues;)Landroid/net/Uri;",
            &[JValue::Object(&uri), JValue::Object(&values)],
        )?;
        if item.is_null() {
            return fail("Falha ao salvar na galeria");
        }
        let stream = call(
            env,
            &resolver,
            "openOutputStream",
            "(Landroid/net/Uri;)Ljava/io/OutputStream;",
            &[JValue::Object(&item)],
        )?;
        if stream.is_null() {
            return fail("Falha ao salvar na galeria");
        }
        let data = env
            .byte_array_from_slice(&bytes)
            .map_err(|_| Error::Fail("galeria".into()))?;
        env.call_method(
            &stream,
            "write",
            "([B)V",
            &[JValue::Object(&JObject::from(data))],
        )
        .map_err(|_| Error::Fail("Falha ao salvar na galeria".into()))?;
        env.call_method(&stream, "close", "()V", &[])
            .map_err(|_| Error::Fail("Falha ao salvar na galeria".into()))?;
        if sdk >= 29 {
            // Publica: tira o IS_PENDING para a imagem aparecer.
            env.call_method(&values, "clear", "()V", &[])
                .map_err(|_| Error::Fail("galeria".into()))?;
            let k = jstring(env, "is_pending")?;
            let pending = call_static(
                env,
                "java/lang/Integer",
                "valueOf",
                "(I)Ljava/lang/Integer;",
                &[JValue::Int(0)],
            )?;
            env.call_method(
                &values,
                "put",
                "(Ljava/lang/String;Ljava/lang/Integer;)V",
                &[JValue::Object(&k), JValue::Object(&pending)],
            )
            .map_err(|_| Error::Fail("Falha ao salvar na galeria".into()))?;
            let null_obj = JObject::null();
            env.call_method(
                &resolver,
                "update",
                "(Landroid/net/Uri;Landroid/content/ContentValues;Ljava/lang/String;[Ljava/lang/String;)I",
                &[
                    JValue::Object(&item),
                    JValue::Object(&values),
                    JValue::Object(&null_obj),
                    JValue::Object(&null_obj),
                ],
            )
            .map_err(|_| Error::Fail("Falha ao salvar na galeria".into()))?;
        }
        Ok(())
    })
}

/// Abre um endereco no navegador do aparelho.
pub fn open_url(url: &str) -> Result<()> {
    let activity_ptr = crate::store::ANDROID_ACTIVITY.load(Ordering::SeqCst);
    if activity_ptr == 0 {
        return fail("Navegador indisponivel");
    }
    let url = url.to_string();
    with_env(|env| {
        let activity = unsafe { JObject::from_raw(activity_ptr as jobject) };
        let action = jstring(env, "android.intent.action.VIEW")?;
        let url_js = jstring(env, &url)?;
        let uri = call_static(
            env,
            "android/net/Uri",
            "parse",
            "(Ljava/lang/String;)Landroid/net/Uri;",
            &[JValue::Object(&url_js)],
        )?;
        let intent_class = env
            .find_class("android/content/Intent")
            .map_err(|_| Error::Fail("navegador".into()))?;
        let intent = env
            .new_object(
                &intent_class,
                "(Ljava/lang/String;Landroid/net/Uri;)V",
                &[JValue::Object(&action), JValue::Object(&uri)],
            )
            .map_err(|_| Error::Fail("navegador".into()))?;
        env.call_method(
            &activity,
            "startActivity",
            "(Landroid/content/Intent;)V",
            &[JValue::Object(&intent)],
        )
        .map_err(|_| Error::Fail("navegador".into()))?;
        Ok(())
    })
}
