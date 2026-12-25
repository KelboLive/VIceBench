//! Pure generators for a freecam flythrough's waypoint list -- the
//! "generate, don't capture" counterpart to manually walking/driving/flying
//! around and pressing Add camera waypoint at each stop (see
//! `commands/scenes.rs::add_cam_waypoint_inner`). No map or road knowledge
//! is assumed or needed: an orbit is pure geometry around a center point.
//! That's honest about what it can promise -- unlike a driving route, nothing here needs to follow a road,
//! because freecam has no collision at all: the camera is detached from the
//! simulation entirely, and only the player's own ped (not the camera) is
//! frozen/hidden for the duration (see `vice_bench_natives.cpp`'s
//! `freecam_start`). A generated orbit can happily pass through geometry a
//! driven route never could.
//!
//! Deliberately a single pattern for now (an orbit) rather than a pattern
//! library -- the thing worth shipping first is "stand somewhere, one
//! click, get a usable establishing shot," not a menu of camera moves no one
//! has asked for yet.

use super::CamWaypoint;

/// How long each leg of a generated orbit takes by default -- matches
/// `DEFAULT_CAM_WAYPOINT_LEG_MS` in `commands/scenes.rs` (manually captured
/// waypoints use the same spacing), so a generated and a hand-captured
/// flythrough glide at the same pace and feel like the same feature.
pub const DEFAULT_ORBIT_LEG_MS: u64 = 3_000;

/// A sensible one-click default: a loop wide enough to read as establishing
/// rather than claustrophobic, a little above head height so it clears most
/// street furniture, and enough points to look smooth without the flythrough
/// dragging on.
pub const DEFAULT_ORBIT_RADIUS: f32 = 15.0;
pub const DEFAULT_ORBIT_HEIGHT: f32 = 3.0;
pub const DEFAULT_ORBIT_POINT_COUNT: u32 = 12;

/// Builds an evenly spaced circular orbit of `point_count` camera stops
/// around `(center_x, center_y, center_z)`, `radius` world units out and
/// `height` world units up from the center's own z, each stop facing inward
/// toward the center -- a classic establishing-shot pan around a subject.
///
/// The game's yaw is 0 facing north (+y) and grows counter-clockwise, so a
/// yaw looks along (-sin, cos): what Kerosene's freecam flies by in game.
///
/// Total: `point_count` of `0` returns an empty list rather than panicking
/// (an empty flythrough is a caller error the pending-scene refusal in
/// `commands/scenes.rs` already catches, not something this function needs
/// to guard against itself).
/// `leg_ms` is how long each step of the orbit takes to glide through --
/// `DEFAULT_ORBIT_LEG_MS` when `None`, same pacing a hand-captured flythrough
/// gets by default. A faster value makes a brisk spin, a slower one a long
/// cinematic drift; this is the orbit's one "pacing" knob, set at generation
/// time (the per-stop duration field in the waypoint editor still works
/// afterward too, same as any other freecam scene).
pub fn generate_orbit(
    center_x: f32,
    center_y: f32,
    center_z: f32,
    radius: f32,
    height: f32,
    point_count: u32,
    leg_ms: Option<u64>,
) -> Vec<CamWaypoint> {
    let leg_ms = leg_ms.unwrap_or(DEFAULT_ORBIT_LEG_MS);
    (0..point_count)
        .map(|i| {
            let angle = (i as f32) / (point_count as f32) * std::f32::consts::TAU;
            let x = center_x + radius * angle.cos();
            let y = center_y + radius * angle.sin();
            let z = center_z + height;
            // Face back toward the center.
            let yaw = (x - center_x).atan2(center_y - y).to_degrees();
            CamWaypoint {
                above_ground: None,
                t_ms: (i as u64) * leg_ms,
                x,
                y,
                z,
                pitch: -height.atan2(radius).to_degrees(),
                yaw,
                leg_ms_override: None,
                label: None,
                ..CamWaypoint::default()
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generate_orbit_produces_the_requested_point_count() {
        let points = generate_orbit(0.0, 0.0, 0.0, 15.0, 3.0, 12, None);
        assert_eq!(points.len(), 12);
    }

    #[test]
    fn generate_orbit_leg_ms_sets_the_pacing() {
        let points = generate_orbit(0.0, 0.0, 0.0, 15.0, 3.0, 4, Some(1_000));
        let t_ms: Vec<u64> = points.iter().map(|p| p.t_ms).collect();
        assert_eq!(t_ms, vec![0, 1_000, 2_000, 3_000]);
    }

    #[test]
    fn generate_orbit_with_no_leg_ms_falls_back_to_the_default() {
        let points = generate_orbit(0.0, 0.0, 0.0, 15.0, 3.0, 3, None);
        let t_ms: Vec<u64> = points.iter().map(|p| p.t_ms).collect();
        assert_eq!(
            t_ms,
            vec![0, DEFAULT_ORBIT_LEG_MS, DEFAULT_ORBIT_LEG_MS * 2]
        );
    }

    #[test]
    fn generate_orbit_with_zero_points_is_total() {
        let points = generate_orbit(0.0, 0.0, 0.0, 15.0, 3.0, 0, None);
        assert!(points.is_empty());
    }

    #[test]
    fn generate_orbit_every_point_sits_at_radius_and_height_from_center() {
        let (cx, cy, cz) = (100.0, -50.0, 20.0);
        let (radius, height) = (15.0, 3.0);
        let points = generate_orbit(cx, cy, cz, radius, height, 8, None);
        for p in &points {
            let dx = p.x - cx;
            let dy = p.y - cy;
            let dist = (dx * dx + dy * dy).sqrt();
            assert!(
                (dist - radius).abs() < 0.001,
                "point ({}, {}) is {dist} from center, expected radius {radius}",
                p.x,
                p.y
            );
            assert!((p.z - (cz + height)).abs() < 0.001);
            let down = -(height / radius).atan().to_degrees();
            assert!((p.pitch - down).abs() < 0.001, "it looks at the centre");
        }
    }

    #[test]
    fn generate_orbit_spaces_waypoints_evenly_in_time() {
        let points = generate_orbit(0.0, 0.0, 0.0, 15.0, 3.0, 4, None);
        let gaps: Vec<u64> = points.windows(2).map(|w| w[1].t_ms - w[0].t_ms).collect();
        assert!(
            gaps.iter().all(|&g| g == DEFAULT_ORBIT_LEG_MS),
            "every leg should take the same default duration: {gaps:?}"
        );
    }

    #[test]
    fn generate_orbit_looks_at_its_center_from_every_stop() {
        for p in generate_orbit(100.0, -50.0, 20.0, 15.0, 3.0, 8, None) {
            let (yaw, pitch) = (p.yaw.to_radians(), p.pitch.to_radians());
            let reach = 15.0 / pitch.cos();
            assert!((p.x - yaw.sin() * pitch.cos() * reach - 100.0).abs() < 0.01);
            assert!((p.y + yaw.cos() * pitch.cos() * reach + 50.0).abs() < 0.01);
            // Level with the player, whose height is their middle.
            assert!((p.z + pitch.tan() * 15.0 - 20.0).abs() < 0.01);
        }
    }

    #[test]
    fn generate_orbit_is_deterministic() {
        let a = generate_orbit(1.0, 2.0, 3.0, 15.0, 3.0, 12, None);
        let b = generate_orbit(1.0, 2.0, 3.0, 15.0, 3.0, 12, None);
        assert_eq!(a.len(), b.len());
        for (pa, pb) in a.iter().zip(b.iter()) {
            assert_eq!(pa.x, pb.x);
            assert_eq!(pa.y, pb.y);
            assert_eq!(pa.yaw, pb.yaw);
        }
    }
}
