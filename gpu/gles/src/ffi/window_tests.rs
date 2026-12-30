//! AImageReader owns an Android window and gives the test the buffer EGL queued to it.
use super::{Egl, Rc};
use crate::GlesDevice;
use exact_gpu_device::*;
use std::{ffi::c_void, ptr::null_mut};

type Ptr = *mut c_void;

#[link(name = "mediandk")]
unsafe extern "C" {
    fn AImageReader_new(w: i32, h: i32, format: i32, count: i32, out: *mut Ptr) -> i32;
    fn AImageReader_getWindow(reader: Ptr, out: *mut Ptr) -> i32;
    fn AImageReader_acquireNextImage(reader: Ptr, out: *mut Ptr) -> i32;
    fn AImageReader_delete(reader: Ptr);
    fn AImage_getPlaneRowStride(image: Ptr, plane: i32, out: *mut i32) -> i32;
    fn AImage_getPlaneData(image: Ptr, plane: i32, out: *mut *mut u8, len: *mut i32) -> i32;
    fn AImage_delete(image: Ptr);
}

fn picture(surface: SurfaceId) -> Frame {
    picture_at(surface, 1)
}

fn picture_at(surface: SurfaceId, generation: u32) -> Frame {
    let texture = Handle::new(1, generation);
    let mut frame = Frame::default();
    frame.bytes.extend([255, 0, 0, 255, 0, 0, 255, 255]);
    frame.commands.push(Command::CreateTexture(
        texture,
        TextureDesc {
            size: Size {
                width: 1,
                height: 2,
            },
            format: Format::Rgba8Unorm,
            usage: TextureUsage::RENDER_ATTACHMENT
                | TextureUsage::COPY_DST
                | TextureUsage::TEXTURE_BINDING,
            samples: SampleCount::One,
            layers: 0,
        },
    ));
    frame.commands.push(Command::WriteTexture(
        texture,
        Rect {
            x: 0,
            y: 0,
            width: 1,
            height: 2,
        },
        ByteRange {
            offset: 0,
            length: 8,
        },
        4,
        0,
    ));
    let present = Command::Present {
        target: PresentTarget::Surface { surface, texture },
    };
    frame.commands.push(present);
    frame
}

#[test]
fn a_replacement_window_shows_the_same_texture_upright_at_full_size() {
    let mut device = GlesDevice::open().unwrap();
    println!("{}", device.adapter());
    let surface = SurfaceId(7);
    let mut frame = picture(surface);
    let present = frame.commands.last().unwrap().clone();
    for side in [16, 32] {
        let (mut reader, mut window, mut image) = (null_mut(), null_mut(), null_mut());
        // SAFETY: the reader owns the window until detach and the image owns its plane.
        // Every out parameter points to a local of the NDK type.
        unsafe {
            assert_eq!(AImageReader_new(side, side, 1, 2, &mut reader), 0);
            assert_eq!(AImageReader_getWindow(reader, &mut window), 0);
            device.attach_android_surface(surface, window).unwrap();
            assert!(device.detach_android_surface(SurfaceId(8)).is_err());
            // Leave the state of a last pass with a zero color write mask.
            device.cx.glColorMask(0, 0, 0, 0);
            // Another device can take this thread between attach and submit.
            let _other = GlesDevice::open().unwrap();
            device.submit(SubmissionId(side as u64), &frame);
            device.finish();
            for reply in device.poll() {
                assert!(
                    matches!(
                        reply.body,
                        ReplyBody::Committed | ReplyBody::Presentation(Presentation::NotReported)
                    ),
                    "{:?}",
                    reply.body
                );
            }
            assert_eq!(AImageReader_acquireNextImage(reader, &mut image), 0);
            let (mut data, mut len, mut stride) = (null_mut(), 0, 0);
            assert_eq!(AImage_getPlaneRowStride(image, 0, &mut stride), 0);
            assert_eq!(AImage_getPlaneData(image, 0, &mut data, &mut len), 0);
            let bytes = std::slice::from_raw_parts(data, len as usize);
            assert_eq!(&bytes[..4], &[255, 0, 0, 255]);
            let end = ((side - 1) * stride + side * 4) as usize;
            assert_eq!(&bytes[end - 4..end], &[0, 0, 255, 255]);
            AImage_delete(image);
            let mut mask = [0; 4];
            (device.cx.calls.glGetIntegerv)(0x0C23, mask.as_mut_ptr());
            assert_eq!(mask, [1; 4]);
            device.detach_android_surface(surface).unwrap();
            AImageReader_delete(reader);
        }
        frame.commands = vec![present.clone()];
        device.submit(SubmissionId(side as u64 + 1), &frame);
        assert!(device.poll().iter().any(
            |r| matches!(&r.body, ReplyBody::Refused(e) if e.reason.contains("not attached"))
        ));
    }
}

#[test]
fn a_failed_pbuffer_bind_still_releases_the_window() {
    unsafe extern "C" fn fail_bind(
        d: super::Ptr,
        draw: super::Ptr,
        read: super::Ptr,
        context: super::Ptr,
    ) -> u32 {
        let egl = Egl::open().unwrap();
        // SAFETY: forward the initial bind and unbind, but fail the switch back.
        unsafe {
            if !context.is_null() && !(egl.eglGetCurrentContext)().is_null() {
                return 0;
            }
            (egl.eglMakeCurrent)(d, draw, read, context)
        }
    }
    let mut device = GlesDevice::open().unwrap();
    let (mut reader, mut window) = (null_mut(), null_mut());
    let id = SurfaceId(1);
    // SAFETY: the reader owns the window through both device lifetimes.
    unsafe {
        assert_eq!(AImageReader_new(16, 16, 1, 2, &mut reader), 0);
        assert_eq!(AImageReader_getWindow(reader, &mut window), 0);
        Rc::get_mut(&mut device.cx).unwrap().egl.eglMakeCurrent = fail_bind;
        let cx = &device.cx;
        assert_ne!(
            (cx.egl.eglMakeCurrent)(cx.display, super::null(), super::null(), super::null()),
            0
        );
        device.attach_android_surface(id, window).unwrap();
        assert!(device.detach_android_surface(id).is_err());
        assert!(device.window.is_none());
        assert!((device.cx.egl.eglGetCurrentContext)().is_null());
        device.submit(SubmissionId(1), &picture(id));
        assert!(device.poll().iter().any(
            |r| matches!(&r.body, ReplyBody::Refused(e) if e.reason.contains("not attached"))
        ));
        let mut next = GlesDevice::open().unwrap();
        next.attach_android_surface(id, window).unwrap();
        let held = next.cx.clone();
        drop(next);
        assert!((held.egl.eglGetCurrentContext)().is_null());
        AImageReader_delete(reader);
    }
}

#[test]
fn a_window_without_a_size_skips_the_swap_and_preserves_frame_errors() {
    unsafe extern "C" fn zero(_: super::Ptr, _: super::Ptr, _: i32, value: *mut i32) -> u32 {
        // SAFETY: eglQuerySurface receives one writable integer.
        unsafe { *value = 0 };
        1
    }
    let mut device = GlesDevice::open().unwrap();
    Rc::get_mut(&mut device.cx).unwrap().egl.eglQuerySurface = zero;
    let (mut reader, mut window, mut image) = (null_mut(), null_mut(), null_mut());
    let id = SurfaceId(1);
    // SAFETY: the reader owns the window until detach.
    unsafe {
        assert_eq!(AImageReader_new(16, 16, 1, 2, &mut reader), 0);
        assert_eq!(AImageReader_getWindow(reader, &mut window), 0);
        device.attach_android_surface(id, window).unwrap();
        let mut frame = picture(id);
        device.submit(SubmissionId(1), &frame);
        assert!(device.poll().iter().any(|r| matches!(
            r.body,
            ReplyBody::Presentation(Presentation::PresentSkipped)
        )));

        frame
            .commands
            .retain(|c| matches!(c, Command::Present { .. }));
        frame.commands.push(Command::Present {
            target: PresentTarget::SharedTexture(Handle::new(1, 1)),
        });
        device.submit(SubmissionId(2), &frame);
        let shared = device.poll();
        frame.commands.pop();
        device.cx.glEnable(0);
        device.submit(SubmissionId(3), &frame);
        let failed = device.poll();
        assert!(
            failed.iter().any(|r| matches!(
                r.body,
                ReplyBody::Presentation(Presentation::PresentSkipped)
            )),
            "{failed:?}"
        );
        assert!(
            shared
                .iter()
                .any(|r| matches!(r.body, ReplyBody::Presentation(Presentation::NotReported))),
            "{shared:?}"
        );
        let expected = "OpenGL ES frame before presentation: GL_INVALID_ENUM";
        assert!(
            failed
                .iter()
                .any(|r| matches!(&r.body, ReplyBody::Fault { reason, .. } if reason == expected))
        );
        assert_ne!(AImageReader_acquireNextImage(reader, &mut image), 0);
        device.detach_android_surface(id).unwrap();
        AImageReader_delete(reader);
    }
}

#[test]
fn window_config_requires_exact_rgba8_without_multisampling() {
    let wide = [16, 16, 16, 16, 0];
    let msaa = [8, 8, 8, 8, 1];
    let exact = [8, 8, 8, 8, 0];
    let missing = super::window_config([wide, msaa]).unwrap_err();
    assert!(
        missing.contains("single-sample RGBA8") && missing.contains("; fix:"),
        "{missing}"
    );
    assert_eq!(super::window_config([wide, msaa, exact]), Ok(2));
}

#[test]
fn a_window_refuses_srgb_a_second_attachment_and_a_lost_device() {
    let mut device = GlesDevice::open().unwrap();
    let mut readers = [null_mut(); 2];
    let mut windows = [null_mut(); 2];
    // SAFETY: each reader owns its window through detach.
    unsafe {
        for i in 0..2 {
            assert_eq!(AImageReader_new(16, 16, 1, 2, &mut readers[i]), 0);
            assert_eq!(AImageReader_getWindow(readers[i], &mut windows[i]), 0);
        }
        device
            .attach_android_surface(SurfaceId(1), windows[0])
            .unwrap();
        assert!(
            device
                .attach_android_surface(SurfaceId(2), windows[1])
                .unwrap_err()
                .contains("already has a window")
        );
        let mut srgb = picture(SurfaceId(1));
        let Command::CreateTexture(_, desc) = &mut srgb.commands[0] else {
            unreachable!()
        };
        desc.format = Format::Rgba8UnormSrgb;
        device.submit(SubmissionId(1), &srgb);
        let replies = device.poll();
        assert!(
            replies.iter().any(|r| matches!(
                &r.body,
                ReplyBody::Refused(e) if e.reason.contains("Android window needs Rgba8Unorm")
            )),
            "{replies:?}"
        );
        device.detach_android_surface(SurfaceId(1)).unwrap();
        device.lost = true;
        assert!(
            device
                .attach_android_surface(SurfaceId(2), windows[1])
                .unwrap_err()
                .contains("device lost")
        );
        for reader in readers {
            AImageReader_delete(reader);
        }
    }
}

#[test]
fn a_hidden_window_keeps_the_picture_for_the_next_visible_update() {
    let mut device = GlesDevice::open_at(4).unwrap();
    let surface = SurfaceId(7);
    let mut frame = picture_at(surface, device.generation());
    let (mut reader, mut window, mut image) = (null_mut(), null_mut(), null_mut());
    // SAFETY: the reader owns the window until detach and the acquired image owns its plane.
    unsafe {
        assert_eq!(AImageReader_new(16, 16, 1, 2, &mut reader), 0);
        assert_eq!(AImageReader_getWindow(reader, &mut window), 0);
        device.attach_android_surface(surface, window).unwrap();
        device.submit(SubmissionId(0), &picture(surface));
        assert!(device.poll().iter().any(|r| matches!(&r.body,
            ReplyBody::Refused(e) if e.reason.contains("stale generation"))));
        for (id, shown, expected) in [
            (1, false, Presentation::PresentSkipped),
            (2, true, Presentation::NotReported),
        ] {
            device.set_android_visible(shown).unwrap();
            device.submit(SubmissionId(id), &frame);
            device.finish();
            let replies = device.poll();
            assert!(replies.iter().all(|r| r.generation == 4));
            assert!(
                replies
                    .iter()
                    .any(|r| matches!(&r.body, ReplyBody::Presentation(p) if *p == expected)),
                "{replies:?}"
            );
            assert_eq!(
                AImageReader_acquireNextImage(reader, &mut image) == 0,
                shown
            );
            frame
                .commands
                .retain(|c| matches!(c, Command::Present { .. }));
        }
        let (mut data, mut len) = (null_mut(), 0);
        assert_eq!(AImage_getPlaneData(image, 0, &mut data, &mut len), 0);
        assert!(len >= 4);
        assert_eq!(std::slice::from_raw_parts(data, 4), &[255, 0, 0, 255]);
        AImage_delete(image);
        device.detach_android_surface(surface).unwrap();
        assert!(device.set_android_visible(true).is_err());
        AImageReader_delete(reader);
    }
}
