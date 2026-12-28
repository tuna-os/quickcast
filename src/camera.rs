//! Camera capture is a separate input, burned into the video after screen cropping.
use anyhow::{Context, Result};
use gst::prelude::*;
use gtk::glib;
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
};

/// Camera frames for window-only recordings. The webcam bubble's capture
/// pushes every frame here, so a recording does not open the camera a second
/// time. `placement` is the bubble's relative position and size, `(x, y,
/// width)`, which the recording follows.
#[derive(Clone, Debug)]
pub struct CameraFeed {
    receiver: Arc<Mutex<glib::WeakRef<gst_app::AppSrc>>>,
    pub placement: Arc<Mutex<(f64, f64, f64)>>,
    scaling: Arc<Mutex<Scaling>>,
}

/// The side length of the square camera picture, in pixels. The preview and the
/// recording share one picture, so it is as large as the larger of the two.
#[derive(Debug, Default)]
struct Scaling {
    preview: i32,
    recording: i32,
    applied: i32,
    filter: glib::WeakRef<gst::Element>,
}

impl Scaling {
    fn apply(&mut self) {
        let size = picture_size(self.preview.max(self.recording));
        if size != self.applied
            && let Some(filter) = self.filter.upgrade()
        {
            filter.set_property("caps", picture_caps(size));
            self.applied = size;
        }
    }
}

fn picture_size(wanted: i32) -> i32 {
    wanted.clamp(160, 960) / 2 * 2
}

fn picture_caps(size: i32) -> gst::Caps {
    gst::Caps::builder("video/x-raw")
        .field("format", "BGRA")
        .field("width", size)
        .field("height", size)
        .field("pixel-aspect-ratio", gst::Fraction::new(1, 1))
        .build()
}

impl CameraFeed {
    /// A feed with no recording attached, placed in `corner` (0 top left,
    /// 1 top right, 2 bottom left, 3 bottom right).
    pub fn new(corner: u32) -> Self {
        Self {
            receiver: Arc::new(Mutex::new(glib::WeakRef::new())),
            placement: Arc::new(Mutex::new((
                f64::from(corner % 2),
                f64::from(corner / 2),
                0.2,
            ))),
            scaling: Arc::default(),
        }
    }

    /// Lets the feed resize the picture that `camera`, a bin holding a
    /// [`circular_filter`], produces.
    pub fn bind_picture(&self, camera: &gst::Bin) {
        let mut scaling = self.scaling.lock().unwrap();
        scaling.filter.set(camera.by_name("camera-size").as_ref());
        scaling.applied = 0;
        scaling.apply();
    }

    pub fn set_preview_size(&self, pixels: i32) {
        let mut scaling = self.scaling.lock().unwrap();
        scaling.preview = pixels;
        scaling.apply();
    }

    fn set_recording_size(&self, pixels: i32) {
        let mut scaling = self.scaling.lock().unwrap();
        scaling.recording = pixels;
        scaling.apply();
    }

    pub fn source(&self) -> Result<gst::Bin> {
        self.set_recording_size(0);
        let source = gst::ElementFactory::make("appsrc")
            .property("is-live", true)
            .property("do-timestamp", true)
            .property("format", gst::Format::Time)
            .property("max-buffers", 2u64)
            .property_from_str("leaky-type", "downstream")
            .build()?
            .downcast::<gst_app::AppSrc>()
            .unwrap();
        *self.receiver.lock().unwrap() = source.downgrade();
        let bin = gst::Bin::new();
        bin.add(&source)?;
        bin.add_pad(&gst::GhostPad::with_target(
            &source.static_pad("src").unwrap(),
        )?)?;
        Ok(bin)
    }

    pub fn place(&self, x: f64, y: f64, width: f64) {
        if x.is_finite() && y.is_finite() && width.is_finite() {
            *self.placement.lock().unwrap() =
                (x.clamp(0.0, 1.0), y.clamp(0.0, 1.0), width.clamp(0.05, 0.8));
        }
    }

    /// Hands one camera sample to the recording, if one is attached.
    pub fn push(&self, sample: &gst::Sample) {
        if let Some(receiver) = self.receiver.lock().unwrap().upgrade()
            && let Some(buffer) = sample.buffer()
        {
            receiver.set_caps(sample.caps().map(ToOwned::to_owned).as_ref());
            let _ = receiver.push_buffer(retimed(buffer));
        }
    }
}

/// A copy of `buffer` without timestamps. The recording has a different
/// running-time origin from the camera preview, so appsrc timestamps the
/// frame on the recording's clock.
fn retimed(buffer: &gst::BufferRef) -> gst::Buffer {
    let mut frame = buffer.copy();
    let frame_mut = frame.make_mut();
    frame_mut.set_pts(None);
    frame_mut.set_dts(None);
    frame
}

pub fn devices() -> Vec<(String, String)> {
    let monitor = gst::DeviceMonitor::new();
    monitor.add_filter(Some("Video/Source"), None);
    if monitor.start().is_err() {
        return Vec::new();
    }
    let mut devices = Vec::new();
    for device in monitor.devices() {
        if let Some(props) = device.properties()
            && let Ok(path) = props.get::<String>("device.path")
            && path.starts_with("/dev/video")
            && !devices.iter().any(|(_, p)| p == &path)
        {
            devices.push((device.display_name().to_string(), path));
        }
    }
    monitor.stop();
    devices.sort();
    devices
}

/// Opens `device`, asking it for a larger mode when the picture will be shown
/// larger than the usual one can fill.
pub fn source(device: &str, wanted: i32) -> Result<gst::Bin> {
    anyhow::ensure!(!device.is_empty(), "Choose a camera before recording");
    let bin = gst::Bin::new();
    let source = gst::ElementFactory::make("v4l2src")
        .property("device", device)
        .property("do-timestamp", true)
        .build()?;
    // decodebin also accepts MJPEG-only cameras; do not assume raw USB frames.
    let decode = gst::ElementFactory::make("decodebin").build()?;
    let circular = circular_filter()?;
    let (width, height) = if wanted > 480 {
        (1280, 720)
    } else {
        (640, 480)
    };
    let caps = format!(
        "video/x-raw,width={width},height={height},framerate=30/1;image/jpeg,width={width},height={height},framerate=30/1;video/x-raw;image/jpeg"
    );
    let capture_caps = gst::ElementFactory::make("capsfilter")
        .property("caps", caps.parse::<gst::Caps>()?)
        .build()?;
    bin.add_many([&source, &capture_caps, &decode, circular.upcast_ref()])?;
    gst::Element::link_many([&source, &capture_caps, &decode])?;
    let sink = circular
        .static_pad("sink")
        .context("Camera converter has no sink")?;
    decode.connect_pad_added(move |_, pad| {
        if !sink.is_linked()
            && let Err(error) = pad.link(&sink)
        {
            tracing::error!(?error, "Cannot link decoded camera video");
        }
    });
    bin.add_pad(&gst::GhostPad::with_target(
        &circular.static_pad("src").unwrap(),
    )?)?;
    Ok(bin)
}

/// Center-crop without stretching and clear the corners before preview/recording split.
pub(crate) fn circular_filter() -> Result<gst::Bin> {
    let bin = gst::parse::bin_from_description(
        "videoconvert ! videoflip name=mirror ! aspectratiocrop aspect-ratio=1/1 ! videoscale ! capsfilter name=camera-size caps=video/x-raw,format=BGRA,width=320,height=320,pixel-aspect-ratio=1/1 ! cairooverlay name=circle",
        true,
    )?;
    bin.by_name("circle")
        .unwrap()
        .connect("draw", false, |values| {
            let context = values[1].get::<gtk::cairo::Context>().unwrap();
            if let Ok((_, _, width, height)) = context.clip_extents()
                && context.save().is_ok()
            {
                context.set_operator(gtk::cairo::Operator::Clear);
                context.set_fill_rule(gtk::cairo::FillRule::EvenOdd);
                context.rectangle(0.0, 0.0, width, height);
                context.new_sub_path();
                context.arc(
                    width / 2.0,
                    height / 2.0,
                    width.min(height) / 2.0,
                    0.0,
                    std::f64::consts::TAU,
                );
                let _ = context.fill();
                let _ = context.restore();
            }
            None
        });
    Ok(bin)
}

// Coordinates are relative to the captured region, never the desktop.
fn geometry(width: i32, height: i32, corner: u32) -> (i32, i32, i32, i32) {
    let margin = (width.min(height) / 40).max(0);
    let w = (width / 5).max(2).min((height * 4 / 9).max(2));
    let h = w;
    let x = if corner.is_multiple_of(2) {
        margin
    } else {
        width - w - margin
    };
    let y = if corner < 2 {
        margin
    } else {
        height - h - margin
    };
    (x.max(0), y.max(0), w, h)
}

pub fn attach(
    pipeline: &gst::Pipeline,
    screen: &gst::Element,
    output: &gst::Element,
    camera: Option<(&CameraFeed, u32)>,
) -> Result<()> {
    let input = camera
        .map(|(device, corner)| device.source().map(|bin| (bin, corner)))
        .transpose()?;
    attach_inputs(
        pipeline,
        screen,
        output,
        input,
        camera.map(|(feed, _)| feed.clone()),
    )
}

fn attach_inputs(
    pipeline: &gst::Pipeline,
    screen: &gst::Element,
    output: &gst::Element,
    camera: Option<(gst::Bin, u32)>,
    feed: Option<CameraFeed>,
) -> Result<()> {
    let compositor = gst::ElementFactory::make("compositor")
        .name("quickcast-compositor")
        // A webcam that sends nothing must not hold up the screen.
        .property("ignore-inactive-pads", true)
        // Without this the compositor starts at once, finds no active input
        // and ends the recording if the first screen frame is late.
        .property_from_str("start-time-selection", "first")
        .build()?;
    let canvas = gst::ElementFactory::make("capsfilter").build()?;
    let scale = gst::ElementFactory::make("videoscale").build()?;
    let size = gst::ElementFactory::make("capsfilter").build()?;
    pipeline.add_many([&compositor, &canvas, &scale, &size])?;
    screen.link_pads(Some("src"), &compositor, Some("sink_0"))?;
    gst::Element::link_many([&compositor, &canvas, &scale, &size, output])?;
    let screen_started = Arc::new(AtomicBool::new(false));
    screen
        .static_pad("src")
        .context("Screen has no source pad")?
        .add_probe(gst::PadProbeType::BUFFER, {
            let screen_started = screen_started.clone();
            move |_, _| {
                screen_started.store(true, Ordering::Relaxed);
                gst::PadProbeReturn::Remove
            }
        });
    let overlay = if let Some((source, corner)) = camera {
        let queue = gst::ElementFactory::make("queue")
            .property_from_str("leaky", "downstream")
            .property("max-size-buffers", 2u32)
            .build()?;
        pipeline.add_many([source.upcast_ref(), &queue])?;
        source.link(&queue)?;
        // The screen sets the size of the video, so it must come first.
        let screen_started = screen_started.clone();
        queue
            .static_pad("sink")
            .context("Camera queue has no sink pad")?
            .add_probe(gst::PadProbeType::BUFFER, move |_, _| {
                if screen_started.load(Ordering::Relaxed) {
                    gst::PadProbeReturn::Remove
                } else {
                    gst::PadProbeReturn::Drop
                }
            });
        queue.link_pads(Some("src"), &compositor, Some("sink_1"))?;
        let pad = compositor.static_pad("sink_1").unwrap();
        pad.set_property("zorder", 1u32);
        Some((pad, corner))
    } else {
        None
    };
    // Follow source resizes and fractional-scale capture dimensions. Fixing the
    // canvas to the screen prevents the camera determining the output extent.
    screen
        .static_pad("src")
        .context("Screen has no source pad")?
        .add_probe(
            gst::PadProbeType::EVENT_DOWNSTREAM | gst::PadProbeType::BUFFER,
            move |pad, info| {
                if let Some(gst::PadProbeData::Event(ref event)) = info.data
                    && let gst::EventView::Caps(caps) = event.view()
                    && let Some(s) = caps.caps().structure(0)
                    && let (Ok(w), Ok(h)) = (s.get::<i32>("width"), s.get::<i32>("height"))
                    && w > 0
                    && h > 0
                {
                    canvas.set_property(
                        "caps",
                        gst::Caps::builder("video/x-raw")
                            .field("width", w)
                            .field("height", h)
                            .build(),
                    );
                    let ratio = (1920.0 / f64::from(w)).min(1080.0 / f64::from(h)).min(1.0);
                    let ow = ((f64::from(w) * ratio) as i32 / 2 * 2).max(2);
                    let oh = ((f64::from(h) * ratio) as i32 / 2 * 2).max(2);
                    size.set_property(
                        "caps",
                        gst::Caps::builder("video/x-raw")
                            .field("width", ow)
                            .field("height", oh)
                            .field("pixel-aspect-ratio", gst::Fraction::new(1, 1))
                            .build(),
                    );
                    if let Some((ref pad, corner)) = overlay {
                        let (x, y, width, height) = geometry(w, h, corner);
                        pad.set_property("xpos", x);
                        pad.set_property("ypos", y);
                        pad.set_property("width", width);
                        pad.set_property("height", height);
                    }
                }
                if let (Some(feed), Some((overlay_pad, _))) = (&feed, &overlay)
                    && let Some(caps) = pad.current_caps()
                    && let Some(s) = caps.structure(0)
                    && let (Ok(w), Ok(h)) = (s.get::<i32>("width"), s.get::<i32>("height"))
                {
                    let (x, y, fraction) = *feed.placement.lock().unwrap();
                    let width = ((f64::from(w) * fraction) as i32).max(2).min(w).min(h);
                    let height = width;
                    overlay_pad.set_property("xpos", (f64::from(w - width) * x) as i32);
                    overlay_pad.set_property("ypos", (f64::from(h - height) * y) as i32);
                    overlay_pad.set_property("width", width);
                    overlay_pad.set_property("height", height);
                    feed.set_recording_size(width);
                }
                gst::PadProbeReturn::Ok
            },
        );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picture_size_follows_the_overlay_within_limits() {
        assert_eq!(picture_size(0), 160);
        assert_eq!(picture_size(385), 384);
        assert_eq!(picture_size(4000), 960);
    }

    /// A directory under the shared temp dir that this process has just
    /// created for itself. A fixed name could be made first by another local
    /// user, who would then choose where the recording is written.
    fn fresh_temp_dir() -> std::path::PathBuf {
        use std::os::unix::fs::DirBuilderExt;
        loop {
            let nanos = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or_default();
            // The name is unique and `create` below refuses an existing one.
            #[allow(clippy::disallowed_methods)]
            let temp_dir = std::env::temp_dir();
            let directory = temp_dir.join(format!("quickcast-test-{}-{nanos}", std::process::id()));
            // `create` fails on a name that already exists, directory or
            // symlink, instead of adopting it.
            match std::fs::DirBuilder::new().mode(0o700).create(&directory) {
                Ok(()) => return directory,
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(error) => panic!("Cannot create {}: {error}", directory.display()),
            }
        }
    }

    #[test]
    fn fresh_temp_dir_is_new_and_private() {
        use std::os::unix::fs::PermissionsExt;
        let first = fresh_temp_dir();
        let second = fresh_temp_dir();
        assert_ne!(first, second);
        for directory in [&first, &second] {
            let metadata = std::fs::symlink_metadata(directory).unwrap();
            assert!(metadata.is_dir());
            assert_eq!(metadata.permissions().mode() & 0o777, 0o700);
            assert_eq!(std::fs::read_dir(directory).unwrap().count(), 0);
            std::fs::remove_dir(directory).unwrap();
        }
    }

    /// The desktop can take a while to send its first frame. The compositor
    /// must wait for it, not end the recording.
    #[test]
    fn a_late_first_screen_frame_does_not_end_the_recording() {
        gst::init().unwrap();
        // No webcam, one that sends nothing, and one that starts first.
        for (with_camera, camera_sends) in [(false, false), (true, false), (true, true)] {
            let caps = "video/x-raw,format=BGRx,width=64,height=48,framerate=30/1"
                .parse::<gst::Caps>()
                .unwrap();
            let screen = gst::ElementFactory::make("appsrc")
                .property("is-live", true)
                .property("do-timestamp", true)
                .property("format", gst::Format::Time)
                .property("caps", &caps)
                .build()
                .unwrap()
                .downcast::<gst_app::AppSrc>()
                .unwrap();
            let output = gst::ElementFactory::make("fakesink")
                .property("signal-handoffs", true)
                .build()
                .unwrap();
            let frames = Arc::new(std::sync::atomic::AtomicUsize::new(0));
            output.connect("handoff", false, {
                let frames = frames.clone();
                move |_| {
                    frames.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    None
                }
            });
            // An encoder does not survive a change of size.
            let sizes = Arc::new(Mutex::new(Vec::new()));
            output
                .static_pad("sink")
                .unwrap()
                .add_probe(gst::PadProbeType::EVENT_DOWNSTREAM, {
                    let sizes = sizes.clone();
                    move |_, info| {
                        if let Some(event) = info.event()
                            && let gst::EventView::Caps(caps) = event.view()
                        {
                            let video = caps.caps().structure(0).unwrap();
                            sizes.lock().unwrap().push((
                                video.get::<i32>("width").unwrap(),
                                video.get::<i32>("height").unwrap(),
                            ));
                        }
                        gst::PadProbeReturn::Ok
                    }
                });
            let pipeline = gst::Pipeline::new();
            pipeline.add_many([screen.upcast_ref(), &output]).unwrap();
            let feed = CameraFeed::new(3);
            attach(
                &pipeline,
                screen.upcast_ref(),
                &output,
                with_camera.then_some((&feed, 3)),
            )
            .unwrap();
            pipeline.set_state(gst::State::Playing).unwrap();

            let camera_caps = "video/x-raw,format=BGRA,width=32,height=32,framerate=30/1"
                .parse::<gst::Caps>()
                .unwrap();
            let push_camera = || {
                if camera_sends {
                    let buffer = gst::Buffer::from_slice(vec![0u8; 32 * 32 * 4]);
                    feed.push(
                        &gst::Sample::builder()
                            .buffer(&buffer)
                            .caps(&camera_caps)
                            .build(),
                    );
                }
            };
            for _ in 0..15 {
                push_camera();
                std::thread::sleep(std::time::Duration::from_millis(33));
            }
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
            while frames.load(std::sync::atomic::Ordering::Relaxed) < 5
                && std::time::Instant::now() < deadline
            {
                push_camera();
                let _ = screen.push_buffer(gst::Buffer::from_slice(vec![0u8; 64 * 48 * 4]));
                std::thread::sleep(std::time::Duration::from_millis(33));
            }
            pipeline.set_state(gst::State::Null).unwrap();
            assert!(
                frames.load(std::sync::atomic::Ordering::Relaxed) >= 5,
                "no video, with_camera: {with_camera}, camera_sends: {camera_sends}"
            );
            let sizes = sizes.lock().unwrap();
            assert!(
                sizes.iter().all(|size| *size == (64, 48)),
                "{sizes:?}, with_camera: {with_camera}, camera_sends: {camera_sends}"
            );
        }
    }

    #[test]
    fn feed_starts_in_its_corner() {
        for (corner, x, y) in [(0, 0.0, 0.0), (1, 1.0, 0.0), (2, 0.0, 1.0), (3, 1.0, 1.0)] {
            assert_eq!(
                *CameraFeed::new(corner).placement.lock().unwrap(),
                (x, y, 0.2)
            );
        }
    }

    #[test]
    fn feed_placement_is_clamped_and_ignores_non_finite_values() {
        let feed = CameraFeed::new(0);
        feed.place(-1.0, 2.0, 0.01);
        assert_eq!(*feed.placement.lock().unwrap(), (0.0, 1.0, 0.05));
        feed.place(0.5, 0.25, 0.9);
        assert_eq!(*feed.placement.lock().unwrap(), (0.5, 0.25, 0.8));
        feed.place(f64::NAN, 0.0, 0.2);
        feed.place(0.0, f64::INFINITY, 0.2);
        assert_eq!(*feed.placement.lock().unwrap(), (0.5, 0.25, 0.8));
    }

    #[test]
    fn retimed_frame_has_no_timestamps_and_the_same_data() {
        gst::init().unwrap();
        let mut buffer = gst::Buffer::from_slice(vec![1u8, 2, 3]);
        {
            let buffer = buffer.get_mut().unwrap();
            buffer.set_pts(gst::ClockTime::from_seconds(5));
            buffer.set_dts(gst::ClockTime::from_seconds(4));
        }
        let frame = retimed(&buffer);
        assert_eq!(frame.pts(), None);
        assert_eq!(frame.dts(), None);
        assert_eq!(frame.map_readable().unwrap().as_slice(), &[1u8, 2, 3]);
        assert_eq!(buffer.pts(), Some(gst::ClockTime::from_seconds(5)));
    }

    #[test]
    fn overlay_stays_in_captured_region() {
        for (width, height) in [(1920, 1080), (3840, 2160), (301, 901), (100, 40)] {
            for corner in 0..4 {
                let (x, y, w, h) = geometry(width, height, corner);
                assert!(x >= 0 && y >= 0 && x + w <= width && y + h <= height);
            }
        }
    }
    #[test]
    fn records_composited_mp4_with_audio() {
        gst::init().unwrap();
        let resources = gtk::gio::Resource::load(crate::config::RESOURCES_FILE).unwrap();
        gtk::gio::resources_register(&resources);
        // CI names a directory to keep the recording in; otherwise use a
        // scratch one and remove it afterwards.
        let (directory, is_scratch) = match std::env::var("QUICKCAST_TEST_DIR") {
            Ok(directory) => {
                let directory = std::path::PathBuf::from(directory);
                std::fs::create_dir_all(&directory).unwrap();
                (directory, false)
            }
            Err(_) => (fresh_temp_dir(), true),
        };
        let file = directory.join("composite.mp4");
        let pipeline = gst::Pipeline::new();
        let screen = gst::parse::bin_from_description(
            "videotestsrc num-buffers=60 pattern=blue ! video/x-raw,width=640,height=360,framerate=30/1 ! identity", true).unwrap();
        let camera = gst::parse::bin_from_description(
            "videotestsrc num-buffers=60 pattern=red ! video/x-raw,width=320,height=240,framerate=30/1 ! identity", true).unwrap();
        let rounded = circular_filter().unwrap();
        let circular_camera = gst::Bin::new();
        circular_camera.add_many([&camera, &rounded]).unwrap();
        camera.link(&rounded).unwrap();
        circular_camera
            .add_pad(&gst::GhostPad::with_target(&rounded.static_pad("src").unwrap()).unwrap())
            .unwrap();
        let audio = gst::parse::bin_from_description(
            "audiotestsrc num-buffers=100 samplesperbuffer=960 ! audio/x-raw,rate=48000 ! queue",
            true,
        )
        .unwrap();
        let video_queue = gst::ElementFactory::make("queue").build().unwrap();
        let sink = gst::ElementFactory::make("filesink")
            .property("location", file.to_str().unwrap())
            .build()
            .unwrap();
        pipeline
            .add_many([screen.upcast_ref(), audio.upcast_ref(), &video_queue, &sink])
            .unwrap();
        attach_inputs(
            &pipeline,
            screen.upcast_ref(),
            &video_queue,
            Some((circular_camera, 3)),
            None,
        )
        .unwrap();
        crate::profile::Profile::from_id("mp4")
            .unwrap()
            .attach(&pipeline, &video_queue, Some(audio.upcast_ref()), &sink)
            .unwrap();
        pipeline.set_state(gst::State::Playing).unwrap();
        let message = pipeline.bus().unwrap().timed_pop_filtered(
            gst::ClockTime::from_seconds(20),
            &[gst::MessageType::Eos, gst::MessageType::Error],
        );
        pipeline.set_state(gst::State::Null).unwrap();
        match message.as_ref().map(|m| m.view()) {
            Some(gst::MessageView::Eos(_)) => {}
            Some(gst::MessageView::Error(error)) => {
                panic!("{}: {:?}", error.error(), error.debug())
            }
            _ => panic!("Synthetic recording did not finalize in 20 seconds"),
        }
        assert!(std::fs::metadata(&file).unwrap().len() > 1000);
        if is_scratch {
            std::fs::remove_dir_all(&directory).unwrap();
        }
    }
}
