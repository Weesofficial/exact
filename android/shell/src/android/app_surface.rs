//! JNI bridge for `dev/exact/shell/ExactAppSurface`, the view of a canvas that an app's own
//! `Surface` draws (LLP 1009). `ExactWorldSurface`, which it extends, has every other callback.
use super::Activity;
use crate::drawn::{modifiers, phase};
use crate::Drawn;
use exact_gpu_surface::{Input, Key, Pinch, Wheel};
use jni::errors::{Result, ThrowRuntimeExAndDefault};
use jni::objects::{JByteArray, JClass, JObject, JString, JValue};
use jni::sys::{jboolean, jlong, JNI_FALSE, JNI_TRUE};
use jni::{jni_sig, jni_str, Env, EnvUnowned, JavaVM, NativeMethod};
use std::ffi::c_void;
use std::sync::Arc;

/// A link whose messages the host hears of on its main thread.
pub(super) fn drawn(env: &Env<'_>, host: &JObject<'_>) -> Result<Drawn> {
    let java = env.get_java_vm()?;
    let view = env.new_weak_ref(host)?;
    let paint = move |font: &exact_gpu_surface::Font<'_>, cluster: Option<&str>| {
        java.attach_current_thread(|env| -> Result<Option<Vec<u8>>> {
            let Some(view) = view.upgrade_local(env)? else {
                return Ok(None);
            };
            let name = env.new_string(font.family)?;
            let text = cluster.map_or_else(|| Ok(JString::null()), |s| env.new_string(s))?;
            let answer = env
                .call_method(
                    &view,
                    jni_str!("onNativeGlyph"),
                    jni_sig!("(Ljava/lang/String;IZFLjava/lang/String;)[B"),
                    &[
                        JValue::Object(&name),
                        JValue::Int(font.weight.into()),
                        JValue::Bool(font.italic),
                        JValue::Float(font.size),
                        JValue::Object(&text),
                    ],
                )?
                .l()?;
            if answer.is_null() {
                return Ok(None);
            }
            let array = JByteArray::cast_local(env, answer)?;
            Ok(Some(env.convert_byte_array(&array)?))
        })
        .ok()
        .flatten()
    };
    let vm = env.get_java_vm()?;
    let host = env.new_weak_ref(host)?;
    Ok(Drawn::new(
        Arc::new(move || {
            let _ = vm.attach_current_thread_for_scope(|env| -> Result<()> {
                if let Some(host) = host.upgrade_local(env)? {
                    env.call_method(&host, jni_str!("onNativeMessage"), jni_sig!("()V"), &[])?;
                }
                Ok(())
            });
        }),
        Arc::new(paint),
    ))
}

entry!(set_args(env, activity, args: JByteArray<'local>) -> () {
    if let Some(drawn) = &activity.drawn {
        drawn.set_args(&env.convert_byte_array(&args)?);
    }
    Ok(())
});

entry!(take_message(env, activity) -> JString<'local> {
    let text = activity.drawn.as_ref().and_then(|drawn| drawn.link.take_message());
    text.map_or(Ok(JString::null()), |text| env.new_string(text))
});

entry!(set_reading(_env, activity, reading: jboolean) -> () {
    if let Some(drawn) = &activity.drawn {
        drawn.set_reading(reading == JNI_TRUE);
    }
    Ok(())
});

entry!(take_description(env, activity) -> JString<'local> {
    let text = activity.drawn.as_ref().and_then(|drawn| drawn.link.take_description());
    text.map_or(Ok(JString::null()), |text| env.new_string(text))
});

entry!(pointer(_env, activity, action: i32, slot: i32, x: f32, y: f32, tool: i32, buttons: i32, meta: i32) -> () {
    if let Some(drawn) = &activity.drawn {
        drawn.step(Input::Pointer(crate::drawn::pointer(action, slot, [x, y], tool, buttons, meta)));
    }
    Ok(())
});

entry!(pinch(_env, activity, action: i32, x: f32, y: f32, scale: f32) -> () {
    if let Some(drawn) = &activity.drawn {
        drawn.step(Input::Pinch(Pinch { phase: phase(action), at: [x, y], scale }));
    }
    Ok(())
});

entry!(wheel(_env, activity, x: f32, y: f32, dx: f32, dy: f32, meta: i32) -> () {
    if let Some(drawn) = &activity.drawn {
        drawn.step(Input::Wheel(Wheel {
            at: [x, y], delta: [dx, dy], precise: false, phase: None, momentum: false,
            modifiers: modifiers(meta),
        }));
    }
    Ok(())
});

entry!(key(env, activity, code: JString<'local>, key: JString<'local>, meta: i32, down: jboolean) -> jboolean {
    let Some(drawn) = &activity.drawn else {
        return Ok(JNI_FALSE);
    };
    let (code, key) = (code.try_to_string(env)?, key.try_to_string(env)?);
    let heard = drawn.key(Key {
        key: &key,
        modifiers: modifiers(meta),
        ..Key::new(&code, down == JNI_TRUE)
    });
    Ok(if heard { JNI_TRUE } else { JNI_FALSE })
});

pub(super) unsafe fn register(vm: &JavaVM) -> bool {
    let methods = unsafe {
        [
            NativeMethod::from_raw_parts(
                jni_str!("nativePointer"),
                jni_str!("(JIIFFIII)V"),
                pointer as *mut c_void,
            ),
            NativeMethod::from_raw_parts(
                jni_str!("nativePinch"),
                jni_str!("(JIFFF)V"),
                pinch as *mut c_void,
            ),
            NativeMethod::from_raw_parts(
                jni_str!("nativeWheel"),
                jni_str!("(JFFFFI)V"),
                wheel as *mut c_void,
            ),
            NativeMethod::from_raw_parts(
                jni_str!("nativeTyped"),
                jni_str!("(JLjava/lang/String;Ljava/lang/String;IZ)Z"),
                key as *mut c_void,
            ),
            NativeMethod::from_raw_parts(
                jni_str!("nativeSetArgs"),
                jni_str!("(J[B)V"),
                set_args as *mut c_void,
            ),
            NativeMethod::from_raw_parts(
                jni_str!("nativeSetReading"),
                jni_str!("(JZ)V"),
                set_reading as *mut c_void,
            ),
            NativeMethod::from_raw_parts(
                jni_str!("nativeTakeDescription"),
                jni_str!("(J)Ljava/lang/String;"),
                take_description as *mut c_void,
            ),
            NativeMethod::from_raw_parts(
                jni_str!("nativeTakeMessage"),
                jni_str!("(J)Ljava/lang/String;"),
                take_message as *mut c_void,
            ),
        ]
    };
    vm.attach_current_thread_for_scope(|env| -> Result<()> {
        #[cfg(feature = "surface-ime")]
        editor::register(env)?;
        let class = env.find_class(jni_str!("dev/exact/shell/ExactAppSurface"))?;
        unsafe { env.register_native_methods(&class, &methods) }
    })
    .is_ok()
}

#[cfg(feature = "surface-ime")]
mod editor {
    use super::*;
    use exact_gpu_surface::Edit;

    entry!(text(env, activity, value: JString<'local>, from: i32, to: i32) -> jboolean {
        let text = value.try_to_string(env)?;
        let edit = if from < 0 {
            Edit::Commit(text)
        } else {
            Edit::Compose { text, marked: [from as u32, to as u32] }
        };
        Ok(send(activity, edit))
    });

    entry!(delete(_env, activity, before: i32, after: i32, points: jboolean) -> jboolean {
        Ok(send(activity, Edit::Delete {
            before: before as u32,
            after: after as u32,
            code_points: points == JNI_TRUE,
        }))
    });

    fn send(activity: &Activity, edit: Edit) -> jboolean {
        if activity
            .drawn
            .as_ref()
            .is_some_and(|drawn| drawn.edit(edit))
        {
            JNI_TRUE
        } else {
            JNI_FALSE
        }
    }

    pub(super) fn register(env: &mut Env<'_>) -> Result<()> {
        let class = env.find_class(jni_str!("dev/exact/shell/ExactSurfaceText"))?;
        // SAFETY: Both static methods take the same live handle as ExactAppSurface.
        unsafe {
            env.register_native_methods(
                &class,
                &[
                    NativeMethod::from_raw_parts(
                        jni_str!("nativeText"),
                        jni_str!("(JLjava/lang/String;II)Z"),
                        text as *mut c_void,
                    ),
                    NativeMethod::from_raw_parts(
                        jni_str!("nativeDelete"),
                        jni_str!("(JIIZ)Z"),
                        delete as *mut c_void,
                    ),
                ],
            )
        }
    }
}
