#![no_std]
#![no_main]

use ps2::prelude::*;

#[ps2::main]
fn main() {
    set_clear_color(rgb(10, 15, 28));

    let cube = spawn_colored_cube([0.0, 0.0, 0.0], 1.25, WHITE);
    let light_marker = spawn_colored_cube([2.4, 1.6, 2.0], 0.22, YELLOW);

    let mut cam_yaw = 0.55f32;
    let mut cam_pitch = 0.35f32;
    let mut cam_dist = 5.8f32;

    let mut light_angle = 0.7f32;
    let mut light_orbit = true;
    let mut spin_cube = true;
    let mut preset = 0u8;

    while next_frame() {
        let dt = dt();
        let p0 = pad(0);

        // 1. Camera orbit (D-Pad or Left Stick) & zoom (L1/R1 or Right Stick Y)
        let mv = p0.move_axis();
        cam_yaw -= mv[0] * 1.9 * dt;
        cam_pitch = (cam_pitch - mv[1] * 1.4 * dt).clamp(-1.25, 1.25);

        let rstick = p0.right_stick_deadzone(0.18);
        let zoom_btn = (if p0.down(Btn::L1) { 1.0 } else { 0.0 })
            - (if p0.down(Btn::R1) { 1.0 } else { 0.0 });
        cam_dist = (cam_dist + (zoom_btn + rstick[1]) * 4.0 * dt).clamp(2.8, 12.0);

        // 2. Interactive toggles
        if p0.just_pressed(Btn::Triangle) {
            spin_cube = !spin_cube;
        }
        if p0.just_pressed(Btn::Square) {
            light_orbit = !light_orbit;
        }
        if p0.just_pressed(Btn::Cross) {
            preset = (preset + 1) % 3;
        }
        if p0.just_pressed(Btn::Start) {
            cam_yaw = 0.55;
            cam_pitch = 0.35;
            cam_dist = 5.8;
            light_angle = 0.7;
            light_orbit = true;
            spin_cube = true;
            preset = 0;
        }

        // 3. Dynamic lighting (auto orbit + manual L2/R2 adjustment)
        if light_orbit {
            light_angle += 1.1 * dt;
        }
        if p0.down(Btn::L2) {
            light_angle -= 1.8 * dt;
        }
        if p0.down(Btn::R2) {
            light_angle += 1.8 * dt;
        }

        let lx = cos(light_angle) * 2.8;
        let ly = 1.5;
        let lz = sin(light_angle) * 2.8;
        set_pos(light_marker, [lx, ly, lz]);

        let (preset_name, key_col, rim_col, ambient) = match preset {
            0 => ("Studio", rgb(255, 245, 230), rgb(90, 150, 255), [0.18, 0.20, 0.26]),
            1 => ("Sunset", ORANGE, rgb(120, 70, 220), [0.22, 0.12, 0.14]),
            _ => ("Cyber Neon", CYAN, MAGENTA, [0.10, 0.12, 0.22]),
        };
        set_ambient_light(ambient[0], ambient[1], ambient[2]);
        set_directional_light(0, [lx, ly, lz], key_col, 0.95);
        set_directional_light(1, [-lx, -0.4, -lz], rim_col, 0.45);
        set_tint(light_marker, key_col);

        if spin_cube {
            rotate(cube, 0.35 * dt, 0.85 * dt, 0.0);
        }

        // 4. Render 3D world + compact HUD
        set_camera_orbit([0.0, 0.0, 0.0], cam_yaw, cam_pitch, cam_dist);
        draw_scene();

        let (sw, sh) = screen_size();
        draw_panel(12.0, 12.0, 292.0, 62.0, rgba(8, 12, 22, 0x60), key_col);
        text_shadow!(22.0, 20.0, WHITE, "Cube 3D | Luz: {} ({:.0} FPS)", preset_name, fps());
        text!(22.0, 38.0, CYAN, "Cam dist: {:.1} | Auto-Luz: {}", cam_dist, if light_orbit { "ON" } else { "OFF" });
        text!(22.0, 54.0, GRAY, "VRAM livre: {} KB", free_vram_kb());

        draw_rect(0.0, (sh - 24) as f32, sw as f32, 24.0, rgba(6, 10, 18, 0x68));
        text!(
            14.0,
            (sh - 17) as f32,
            YELLOW,
            "D-Pad/Stick:Cam | L1/R1:Zoom | L2/R2:Luz | X:Preset | []:Luz | /\\:Giro"
        );
    }
}