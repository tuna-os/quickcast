use anyhow::{Context, Ok, Result, ensure};
use gst::prelude::*;

use std::{os::unix::io::RawFd, path::PathBuf, sync::Mutex};

use crate::{
    capture::{CaptureCrop, CaptureStream, make_videosrc_bin},
    device::{self, DeviceClass},
    profile::Profile,
};

const AUDIO_SAMPLE_RATE: i32 = 48_000;

/// How far ahead of its arrival a sound buffer can be stamped before we call
/// the stamp wrong. The wrong stamps are more than a year ahead.
const MAX_AUDIO_LEAD: gst::ClockTime = gst::ClockTime::from_seconds(3600);

#[derive(Debug)]
#[must_use]
pub struct PipelineBuilder {
    file_path: PathBuf,
    framerate: gst::Fraction,
    profile: Profile,
    fd: RawFd,
    streams: Vec<CaptureStream>,
    record_desktop_audio: bool,
    record_microphone: bool,
    camera: Option<(crate::camera::CameraFeed, u32)>,
    crop: Option<CaptureCrop>,
}

impl PipelineBuilder {
    pub fn new(
        file_path: PathBuf,
        framerate: gst::Fraction,
        profile: Profile,
        fd: RawFd,
        streams: Vec<CaptureStream>,
    ) -> Self {
        Self {
            file_path,
            framerate,
            profile,
            fd,
            streams,
            record_desktop_audio: false,
            record_microphone: false,
            camera: None,
            crop: None,
        }
    }

    pub fn record_desktop_audio(&mut self, record_desktop_audio: bool) -> &mut Self {
        self.record_desktop_audio = record_desktop_audio;
        self
    }

    pub fn record_microphone(&mut self, record_microphone: bool) -> &mut Self {
        self.record_microphone = record_microphone;
        self
    }

    pub fn camera(&mut self, device: crate::camera::CameraFeed, corner: u32) -> &mut Self {
        self.camera = Some((device, corner));
        self
    }

    pub fn crop(&mut self, crop: CaptureCrop) -> &mut Self {
        self.crop = Some(crop);
        self
    }

    /// Builds the pipeline.
    ///
    ///                        (If has crop)
    ///                        |             |
    ///                        v             v
    /// pipewiresrc-bin -> videoscale -> videocrop -> queue -> |
    ///                                                        | -> profile.attach -> filesink
    ///                               pulsesrc-bin -> queue -> |
    pub fn build(&self) -> Result<gst::Pipeline> {
        tracing::debug!(
            file_path = %self.file_path.display(),
            framerate = ?self.framerate,
            profile = ?self.profile.id(),
            fd = self.fd,
            stream_len = self.streams.len(),
            streams = ?self.streams,
            record_desktop_audio = ?self.record_desktop_audio,
            record_microphone = ?self.record_microphone,
            crop = ?self.crop,
        );

        let pipeline = gst::Pipeline::new();

        let videosrc_bin = make_videosrc_bin(self.fd, &self.streams, self.framerate)
            .context("Failed to create videosrc bin")?;
        let videoenc_queue = gst::ElementFactory::make("queue")
            .name("kooha-videoenc-queue")
            .build()?;
        let filesink = gst::ElementFactory::make("filesink")
            .property(
                "location",
                self.file_path
                    .to_str()
                    .context("Could not convert file path to string")?,
            )
            .build()?;
        pipeline.add_many([videosrc_bin.upcast_ref(), &videoenc_queue, &filesink])?;

        if let Some(ref crop) = self.crop {
            let videoscale = gst::ElementFactory::make("videoscale").build()?;
            let videocrop = make_videocrop(crop)?;
            pipeline.add_many([&videoscale, &videocrop])?;

            // x264enc requires even resolution.
            let (stream_width, stream_height) = crop.stream_size;
            let videoscale_caps = gst::Caps::builder("video/x-raw")
                .field("width", round_to_even(stream_width))
                .field("height", round_to_even(stream_height))
                .build();

            videosrc_bin.link(&videoscale)?;
            videoscale.link_filtered(&videocrop, &videoscale_caps)?;
            crate::camera::attach(
                &pipeline,
                &videocrop,
                &videoenc_queue,
                self.camera.as_ref().map(|(d, c)| (d, *c)),
            )?;
        } else {
            crate::camera::attach(
                &pipeline,
                videosrc_bin.upcast_ref(),
                &videoenc_queue,
                self.camera.as_ref().map(|(d, c)| (d, *c)),
            )?;
        }

        let audioenc_queue = if self.record_desktop_audio || self.record_microphone {
            debug_assert!(self.profile.supports_audio());

            let pulsesrcs = [
                self.record_desktop_audio
                    .then(|| make_pulsesrc(DeviceClass::Sink, "kooha-desktop-audio-src")),
                self.record_microphone
                    .then(|| make_pulsesrc(DeviceClass::Source, "kooha-microphone-src")),
            ];
            let audiosrc_bin = make_audiosrc_bin(
                &pulsesrcs
                    .into_iter()
                    .flatten()
                    .collect::<Result<Vec<_>>>()?,
            )
            .context("Failed to create audiosrc bin")?;
            let audioenc_queue = gst::ElementFactory::make("queue")
                .name("kooha-audioenc-queue")
                .build()?;

            pipeline.add_many([audiosrc_bin.upcast_ref(), &audioenc_queue])?;
            audiosrc_bin.link(&audioenc_queue)?;

            Some(audioenc_queue)
        } else {
            None
        };

        self.profile
            .attach(
                &pipeline,
                &videoenc_queue,
                audioenc_queue.as_ref(),
                &filesink,
            )
            .with_context(|| {
                format!(
                    "Failed to attach profile `{}` to pipeline",
                    self.profile.id()
                )
            })?;

        Ok(pipeline)
    }
}

/// Create a videocrop element that removes `crop` from the stream edges.
fn make_videocrop(crop: &CaptureCrop) -> Result<gst::Element> {
    let videocrop = gst::ElementFactory::make("videocrop")
        .property("top", crop.top)
        .property("left", crop.left)
        .property("right", crop.right)
        .property("bottom", crop.bottom)
        .build()?;
    Ok(videocrop)
}

/// Creates a new audio src element with the given name.
///
/// If the class is already a source, it will return the device name as is,
/// otherwise, if it is a sink, it will append `.monitor` to the device name.
fn make_pulsesrc(class: DeviceClass, element_name: &str) -> Result<gst::Element> {
    let device = device::find_default(class)?;

    let pulsesrc = gst::ElementFactory::make("pulsesrc")
        .name(element_name)
        .property("provide-clock", false)
        .property("do-timestamp", true)
        .build()?;

    match class {
        DeviceClass::Sink => {
            let pulsesink = device.create_element(None)?;
            let device_name = pulsesink
                .property::<Option<String>>("device")
                .context("No device name")?;
            ensure!(!device_name.is_empty(), "Empty device name");

            let monitor_name = format!("{}.monitor", device_name);
            pulsesrc.set_property("device", &monitor_name);

            tracing::debug!("Found desktop audio with name `{}`", monitor_name);
        }
        DeviceClass::Source => {
            device.reconfigure_element(&pulsesrc)?;

            let device_name = pulsesrc
                .property::<Option<String>>("device")
                .context("No device name")?;
            ensure!(!device_name.is_empty(), "Empty device name");

            tracing::debug!("Found microphone with name `{}`", device_name);
        }
    }

    let src_pad = pulsesrc.static_pad("src").context("No pulsesrc src pad")?;
    repair_wrapped_timestamps(&src_pad);

    Ok(pulsesrc)
}

/// Repairs the timestamps of a sound source whose first buffer came too early.
///
/// When a sound device delivers its first two segments before the pipeline clock
/// reaches the second one, `GstAudioBaseSrc` moves its ring buffer back by one
/// segment. That count is unsigned, so it wraps, and every buffer from then on is
/// stamped more than a year ahead. `audiomixer` then keeps that sound queued for a
/// time that never comes. The sound is missing from the recording, and stopping
/// waits forever for the source, which is blocked on the full queue.
///
/// `do-timestamp` puts the real arrival time in the DTS. The first wrong buffer
/// gives the size of the error, and it is the same for all later buffers, so
/// they stay exactly one after the other.
fn repair_wrapped_timestamps(src_pad: &gst::Pad) {
    let error = Mutex::new(None::<gst::ClockTime>);

    src_pad.add_probe(gst::PadProbeType::BUFFER, move |_, info| {
        let Some(buffer) = info.buffer_mut() else {
            return gst::PadProbeReturn::Ok;
        };
        let (Some(pts), Some(arrival)) = (buffer.pts(), buffer.dts()) else {
            return gst::PadProbeReturn::Ok;
        };

        if pts > arrival + MAX_AUDIO_LEAD {
            let error = *error.lock().unwrap().get_or_insert_with(|| {
                tracing::warn!(%pts, %arrival, "Repairing wrapped sound timestamps");
                pts - arrival
            });
            buffer.make_mut().set_pts(pts.saturating_sub(error));
        }

        gst::PadProbeReturn::Ok
    });
}

/// Creates a bin with a src pad for a pulse audio device
///
/// pulsesrc1 -> audiorate -> |
///                           |
/// pulsesrc2 -> audiorate -> | -> audiomixer
///                           |
/// pulsesrcn -> audiorate -> |
fn make_audiosrc_bin<'a>(
    pulsesrcs: impl IntoIterator<Item = &'a gst::Element>,
) -> Result<gst::Bin> {
    let bin = gst::Bin::builder().name("kooha-pulsesrc-bin").build();

    let caps = gst::Caps::builder_full()
        .structure(
            gst::Structure::builder("audio/x-raw")
                .field("rate", AUDIO_SAMPLE_RATE)
                .field("channels", 2)
                .build(),
        )
        .structure(
            gst::Structure::builder("audio/x-raw")
                .field("rate", AUDIO_SAMPLE_RATE)
                .field("channels", 1)
                .build(),
        )
        .build();

    let audiomixer = gst::ElementFactory::make("audiomixer")
        .property("latency", gst::ClockTime::from_seconds(2))
        .build()?;
    let audiomixer_capsfilter = gst::ElementFactory::make("capsfilter")
        .property("caps", &caps)
        .build()?;
    bin.add_many([&audiomixer, &audiomixer_capsfilter])?;
    audiomixer.link(&audiomixer_capsfilter)?;

    let src_pad = audiomixer_capsfilter.static_pad("src").unwrap();
    bin.add_pad(&gst::GhostPad::with_target(&src_pad)?)?;

    for pulsesrc in pulsesrcs {
        let audiorate = gst::ElementFactory::make("audiorate")
            .property("skip-to-first", true)
            .build()?;

        bin.add_many([pulsesrc, &audiorate])?;
        pulsesrc.link_filtered(&audiorate, &caps)?;
        audiorate.link_pads(None, &audiomixer, Some("sink_%u"))?;
    }

    Ok(bin)
}

fn round_to_even(number: i32) -> i32 {
    number / 2 * 2
}

#[cfg(test)]
mod test {
    use super::*;

    macro_rules! assert_even {
        ($number:expr) => {
            assert_eq!($number % 2, 0)
        };
    }

    #[test]
    fn odd_round_to_even() {
        assert_even!(round_to_even(5));
        assert_even!(round_to_even(101));
    }

    #[test]
    fn even_round_to_even() {
        assert_even!(round_to_even(50));
        assert_even!(round_to_even(4));
    }

    #[test]
    fn round_to_even_goes_to_the_nearest_even_number_toward_zero() {
        assert_eq!([4, 5, 101].map(round_to_even), [4, 4, 100]);
    }

    #[test]
    fn build_fails_without_streams() {
        gst::init().unwrap();
        let resources = gtk::gio::Resource::load(crate::config::RESOURCES_FILE).unwrap();
        gtk::gio::resources_register(&resources);

        let err = PipelineBuilder::new(
            PathBuf::from("unused.webm"),
            gst::Fraction::from_integer(30),
            Profile::from_id("webm-vp8").unwrap().clone(),
            -1,
            Vec::new(),
        )
        .build()
        .unwrap_err();

        assert_eq!(err.root_cause().to_string(), "No streams provided");
    }

    #[test]
    fn audiosrc_bin_mixes_every_source_into_one_pad() {
        gst::init().unwrap();

        let sources = [(); 2].map(|()| gst::ElementFactory::make("audiotestsrc").build().unwrap());
        let bin = make_audiosrc_bin(&sources).unwrap();

        assert_eq!(bin.src_pads().len(), 1);
        for source in &sources {
            assert_eq!(source.parent().as_ref(), Some(bin.upcast_ref()));
            assert!(source.static_pad("src").unwrap().is_linked());
        }
    }

    const BUFFER_DURATION: gst::ClockTime = gst::ClockTime::from_mseconds(10);

    /// Pushes 10 ms buffers through the repair, and returns the PTS of each one.
    ///
    /// Each item is the PTS and the arrival time of a buffer.
    fn repair(times: &[(gst::ClockTime, gst::ClockTime)]) -> Vec<gst::ClockTime> {
        gst::init().unwrap();

        let src_pad = gst::Pad::new(gst::PadDirection::Src);
        let sink_pad = gst::Pad::builder(gst::PadDirection::Sink)
            .chain_function(|_, _, _| std::result::Result::Ok(gst::FlowSuccess::Ok))
            .build();
        repair_wrapped_timestamps(&src_pad);

        let received = std::sync::Arc::new(Mutex::new(Vec::new()));
        let sink_received = received.clone();
        sink_pad.add_probe(gst::PadProbeType::BUFFER, move |_, info| {
            let pts = info.buffer().and_then(|buffer| buffer.pts()).unwrap();
            sink_received.lock().unwrap().push(pts);
            gst::PadProbeReturn::Ok
        });

        src_pad.link(&sink_pad).unwrap();
        sink_pad.set_active(true).unwrap();
        src_pad.set_active(true).unwrap();
        src_pad.push_event(gst::event::StreamStart::new("sound"));
        src_pad.push_event(gst::event::Segment::new(&gst::FormattedSegment::<
            gst::ClockTime,
        >::new()));

        for (pts, arrival) in times {
            let mut buffer = gst::Buffer::new();
            let buffer_mut = buffer.get_mut().unwrap();
            buffer_mut.set_pts(*pts);
            buffer_mut.set_dts(*arrival);
            buffer_mut.set_duration(BUFFER_DURATION);
            src_pad.push(buffer).unwrap();
        }

        let received = received.lock().unwrap();
        received.clone()
    }

    #[test]
    fn wrapped_sound_timestamps_are_repaired_without_gaps() {
        // Seen on a real desktop: the first buffer of 10 ms had number 2^32 + 1.
        let wrapped = BUFFER_DURATION * ((1 << 32) + 1);
        let arrivals = [8, 30, 50, 51].map(gst::ClockTime::from_mseconds);
        let times = arrivals
            .iter()
            .zip(0..)
            .map(|(arrival, index)| (wrapped + BUFFER_DURATION * index, *arrival))
            .collect::<Vec<_>>();

        assert_eq!(
            repair(&times),
            [8, 18, 28, 38].map(gst::ClockTime::from_mseconds)
        );
    }

    #[test]
    fn good_sound_timestamps_are_kept() {
        let times = [(50, 42), (60, 44), (70, 95)].map(|(pts, dts)| {
            (
                gst::ClockTime::from_mseconds(pts),
                gst::ClockTime::from_mseconds(dts),
            )
        });

        assert_eq!(repair(&times), times.map(|(pts, _)| pts));
    }

    #[test]
    fn sound_timestamps_are_repaired_only_past_the_maximum_lead() {
        let arrival = gst::ClockTime::from_seconds(1);
        let limit = arrival + MAX_AUDIO_LEAD;
        let past_limit = limit + gst::ClockTime::from_nseconds(1);

        assert_eq!(
            repair(&[(limit, arrival), (past_limit, arrival)]),
            [limit, arrival]
        );
    }
}
