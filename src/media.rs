#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlaybackState {
    Paused,
    Playing,
    Rewinding,
    FastForwarding,
    Unknown(u8),
}

#[derive(Debug, Clone, Default)]
pub struct MediaState {
    pub player: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub title: Option<String>,
    pub duration: Option<f64>,
    pub playback: Option<PlaybackState>,
    pub playback_rate: Option<f64>,
    pub elapsed: Option<f64>,
    pub volume: Option<f64>,
}

fn parse_number(value: &str) -> Option<f64> {
    value.parse::<f64>().ok().filter(|n| n.is_finite())
}

impl MediaState {
    pub fn update(&mut self, data: &[u8]) -> bool {
        if data.len() < 3 {
            return false;
        }

        let entity = data[0];
        let attribute = data[1];
        let flags = data[2];

        if flags & 0x01 != 0 {
            return false;
        }

        let Ok(value) = std::str::from_utf8(&data[3..]) else {
            return false;
        };

        match (entity, attribute) {
            (0x00, 0x00) => {
                self.player = Some(value.to_owned());
            }

            (0x00, 0x01) => {
                let parts: Vec<&str> = value.split(',').collect();

                if parts.len() != 3 {
                    return false;
                }

                let Ok(state) = parts[0].parse::<u8>() else {
                    return false;
                };

                let Some(rate) = parse_number(parts[1]) else {
                    return false;
                };

                let Some(elapsed) = parse_number(parts[2]) else {
                    return false;
                };

                if elapsed < 0.0 {
                    return false;
                }

                self.playback = Some(match state {
                    0 => PlaybackState::Paused,
                    1 => PlaybackState::Playing,
                    2 => PlaybackState::Rewinding,
                    3 => PlaybackState::FastForwarding,
                    n => PlaybackState::Unknown(n),
                });

                self.playback_rate = Some(rate);
                self.elapsed = Some(elapsed);
            }

            (0x00, 0x02) => {
                let Some(volume) = parse_number(value) else {
                    return false;
                };

                if !(0.0..=1.0).contains(&volume) {
                    return false;
                }

                self.volume = Some(volume);
            }

            (0x02, 0x00) => {
                self.artist = Some(value.to_owned());
            }

            (0x02, 0x01) => {
                self.album = Some(value.to_owned());
            }

            (0x02, 0x02) => {
                self.title = Some(value.to_owned());
            }

            (0x02, 0x03) => {
                let Some(duration) = parse_number(value) else {
                    return false;
                };

                if duration < 0.0 {
                    return false;
                }

                self.duration = Some(duration);
            }

            _ => return false,
        }

        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn track_metadata() {
        let mut state = MediaState::default();

        assert!(state.update(b"\x02\x00\x00Yorushika"));
        assert!(state.update(b"\x02\x01\x00Elma"));
        assert!(state.update(b"\x02\x02\x00Evening Calm, Somewhere, Fireworks"));
        assert!(state.update(b"\x02\x03\x00198.533"));

        assert_eq!(state.artist.as_deref(), Some("Yorushika"));
        assert_eq!(state.album.as_deref(), Some("Elma"));
        assert_eq!(state.duration, Some(198.533));
    }

    #[test]
    fn playback_metadata() {
        let mut state = MediaState::default();

        assert!(state.update(b"\x00\x01\x001,1.0,57.810"));

        assert_eq!(state.playback, Some(PlaybackState::Playing));
        assert_eq!(state.playback_rate, Some(1.0));
        assert_eq!(state.elapsed, Some(57.810));

        assert!(state.update(b"\x00\x01\x000,0.0,60.0"));

        assert_eq!(state.playback, Some(PlaybackState::Paused));
    }

    #[test]
    fn volume_metadata() {
        let mut state = MediaState::default();

        assert!(state.update(b"\x00\x02\x000.139274"));
        assert_eq!(state.volume, Some(0.139274));

        assert!(state.update(b"\x00\x02\x000"));
        assert_eq!(state.volume, Some(0.0));
    }

    #[test]
    fn invalid_packets() {
        let mut state = MediaState::default();

        assert!(!state.update(&[]));
        assert!(!state.update(&[0x02, 0x00]));
        assert!(!state.update(b"\x00\x01\x00invalid"));
        assert!(!state.update(b"\x00\x02\x002.0"));
        assert!(!state.update(b"\x02\x00\x01Truncated"));
    }
}
