# 💡 Iluminação, Câmera, Fog & Sombras (`ps2::render3d`)

`🌍 No prelude` (`use ps2::prelude::*;`) · Controles avançados: `use ps2::render3d::{Render3d, Camera, CameraCtrl, ShadowProjector};`

Sistema completo de 4 luzes simultâneas (direcionais e pontuais com atenuação e destaque especular Blinn-Phong), neblina por hardware do GS (`FOGCOL`), sombras planares projetadas, câmera orbital, câmera de terceira pessoa `FollowCamera` com anti-clipping por raycast e projeção 3D→2D.

---

## 💡 Quando Usar

- Configurar até 4 fontes de luz (sol + tochas/lâmpadas pontuais) com especular em tempo real.
- Ativar neblina atmosférica nativa no GS sem custo de CPU (`set_fog`).
- Projetar sombras planares no solo (`set_shadow_plane` + `.cast_shadow(true)`).
- Implementar câmera orbital de inspeção ou câmera 3ª pessoa suave com `FollowCamera`.
- Projetar posições 3D na tela (`project_to_screen`) para barras de vida e indicadores HUD.

---

## 🎯 Exemplo de Uso

```rust
use ps2::prelude::*;

// 1. Sistema de 4 luzes em um único lock
let lights = LightSystem::new([0.14, 0.16, 0.22])
    .with_light(
        0,
        LightSlot::directional([0.4, 0.8, 0.3], rgb(255, 244, 220), 1.0)
            .with_specular_rgb([0.35, 0.35, 0.35], 24.0),
    )
    .with_light(
        1,
        LightSlot::point([2.0, 1.5, 0.0], rgb(255, 140, 40), 1.0, 8.0)
            .with_specular(rgb(255, 180, 80), 0.6, 32.0),
    );
set_light_system(lights);

// 2. Fog por hardware + sombras planares no chão Y = 0
set_fog(rgb(12, 22, 38), 18.0, 65.0);
set_shadow_plane(0.0, 0.45, ShadowMode::Alpha);

// 3. Câmera de 3ª pessoa com suavização e anti-clipping
let mut cam = FollowCamera::new(Vec3::new(0.0, 3.2, 6.5));
cam.update_ignoring(player_pos, player_yaw, player_speed, dt(), player_id);

// 4. Marcador HUD sobre um inimigo 3D
if let Some((sx, sy, _z)) = project_to_screen(enemy_pos) {
    text!(sx - 20.0, sy - 16.0, YELLOW, "BOSS");
}
```

---

## 📖 Referência da API

### Iluminação (`LightSystem` & `LightSlot`)

| Função / Método | Descrição | Exemplo Rápido |
|---|---|---|
| `set_ambient_light(r, g, b)` | Define a cor ambiente global em `0.0..=1.0`. | `set_ambient_light(0.18, 0.20, 0.26);` |
| `set_directional_light(slot, dir, color, intensity)` | Configura luz direcional no slot `0..=3`. | `set_directional_light(0, [0.4, 0.8, 0.3], WHITE, 1.0);` |
| `set_point_light(slot, pos, color, intensity, range)` | Configura luz pontual com atenuação por distância no slot `0..=3`. | `set_point_light(1, p, ORANGE, 1.0, 10.0);` |
| `disable_light(slot)` | Desliga o slot de luz `0..=3`. | `disable_light(2);` |
| `LightSlot::directional(dir, color, intensity)` | Constrói slot direcional (aceita `.with_specular(col, str, pow)` e `.with_specular_rgb(rgb, pow)`). | `LightSlot::directional(d, WHITE, 1.0)` |
| `LightSlot::point(pos, color, intensity, range)` | Constrói slot pontual com alcance e especular opcional. | `LightSlot::point(p, CYAN, 1.0, 8.0)` |
| `LightSlot::disabled()` | Slot desligado explícito. | `set_light_slot(3, LightSlot::disabled());` |
| `LightSystem::new(ambient).with_light(slot, ls)` | Agrupa ambiente + até 4 luzes para aplicação atômica. | `set_light_system(sys);` |
| `set_light_slot(slot, ls)` / `set_light_system(sys)` | Aplica um único slot ou o sistema completo de luzes em um lock. | `set_light_system(lights);` |

### Fog GS & Sombras Planares

| Função / Método | Descrição | Exemplo Rápido |
|---|---|---|
| `set_fog(color, near, far)` | Ativa fog por hardware do GS (`FOGCOL` + `XYZF2` + `PRIM.FGE`). | `set_fog(rgb(10, 20, 35), 15.0, 60.0);` |
| `set_fog_config(FogConfig)` / `disable_fog()` | Aplica `FogConfig` completo ou desativa a neblina. | `disable_fog();` |
| `set_shadow_plane(ground_y, opacity, mode)` | Ativa sombras planares (`ShadowMode::Alpha` ou `ShadowMode::Darken`). | `set_shadow_plane(0.0, 0.4, ShadowMode::Alpha);` |
| `set_shadow_light_dir(dir)` / `set_shadows(cfg)` / `disable_shadows()` | Ajusta direção da sombra, aplica `ShadowPlaneConfig` ou desliga sombras. | `set_shadow_light_dir([0.3, -1.0, 0.2]);` |
| `ShadowProjector::new(pos, radius, ground_y, light_dir)` | Calcula manualmente um quad de sombra planar (`shadow_quad() -> [Vec4; 4]`). | `let q = shadow.shadow_quad();` |

### Câmera, `FollowCamera` & Projeção 3D→2D

| Função / Método | Descrição | Exemplo Rápido |
|---|---|---|
| `set_camera(pos, target)` | Posiciona a câmera olhando para `target`. | `set_camera([0.0, 3.0, 6.0], [0.0, 1.0, 0.0]);` |
| `set_camera_orbit(target, yaw, pitch, dist)` | Câmera orbital pronta usando `sin`/`cos` rápidos do COP1. | `set_camera_orbit(center, yaw, 0.4, 8.0);` |
| `set_camera_fov(deg)` / `camera_pos()` | Ajusta FOV vertical em graus ou lê a posição atual da câmera. | `set_camera_fov(65.0);` |
| `FollowCamera::new(offset)` | Câmera 3ª pessoa com mola amortecida, FOV dinâmico e wall-avoidance (`update`, `update_ignoring`). | `cam.update_ignoring(p, yaw, spd, dt(), player);` |
| `project_to_screen(pos) -> Option<(f32, f32, f32)>` | Projeta coordenada 3D para `(x, y, z)` na tela (retorna `None` se atrás da câmera). | `if let Some((x, y, _)) = project_to_screen(p) {}` |
| `Render3d::set_view(fov_deg, near, far)` | Configura FOV e planos de recorte `near`/`far`. | `Render3d::set_view(60.0, 0.1, 200.0);` |
| `Render3d::orbit_camera` / `turn_camera` / `pan_camera` / `dolly_camera` | Controles de câmera avançados (orbital, FPS, pan e zoom). | `Render3d::turn_camera(dyaw, dpitch);` |

---

> 🔗 **Veja também:** [Mundo 3D & Entidades](world-and-3d.md) · [Desenho 2D & Billboards](draw-2d.md) · [Física 3D](physics.md) · [Índice da API](README.md)
