# 💥 Física 3D AABB (`ps2::physics`)

`🌍 No prelude` (`use ps2::prelude::*;`) · Também disponível em `use ps2::physics::*;`

Motor de física AABB 3D zero-allocation com resolução de colisões sólidas eixo-a-eixo (`X → Z → Y`) via swept AABB 1D (evitando *tunneling* em velocidades altas), coleta automática de *triggers* (moedas, checkpoints, portais) e *raycasting* com normal exata por face.

---

## 💡 Quando Usar

- Movimentação de personagens em jogos de plataforma, ação ou exploração 3D (`move_and_slide`).
- Detectar coleta de itens, zonas de perigo e checkpoints sem bloquear o movimento (`Collider::trigger`).
- Câmera anti-clipping contra paredes, linha de visão de inimigos ou tiros instantâneos (`raycast_world_ignoring`).

---

## 🎯 Exemplo de Uso

```rust
use ps2::prelude::*;

let floor = Entity::plane([0.0, 0.0, 0.0], [16.0, 16.0])
    .tint(rgb(60, 80, 120))
    .collider(Collider::solid_box([16.0, 0.5, 16.0]))
    .spawn();

let coin = Entity::sphere([2.0, 0.8, 0.0], 0.4)
    .tint(YELLOW)
    .collider(Collider::trigger([0.6, 0.6, 0.6]))
    .spawn();

let player = Entity::box_mesh([0.0, 1.0, 0.0], [0.8, 1.2, 0.8])
    .tint(CYAN)
    .collider(Collider::solid_box([0.8, 1.2, 0.8]))
    .spawn();

// Loop de física
let res = move_and_slide(player, Vec3::new(vx * dt(), vy * dt(), vz * dt()));
if res.grounded {
    vy = 0.0;
}
if res.hit_ceiling && vy > 0.0 {
    vy = 0.0;
}
if res.triggers.contains(&Some(coin)) {
    coin.despawn();
}

// Raycast ignorando o próprio jogador
if let Some(hit) = raycast_world_ignoring(eye, forward, 15.0, 0xFF, player) {
    let _impact = hit.point;
    let _normal = hit.normal;
}
```

---

## 📖 Referência da API

### Colliders

| Função / Método | Descrição | Exemplo Rápido |
|---|---|---|
| `Collider::solid_box(size)` | Cria collider AABB sólido com dimensões totais `[w, h, d]`. | `Collider::solid_box([1.0, 2.0, 1.0])` |
| `Collider::trigger(size)` | Cria collider AABB não-sólido (dispara `SlideResult::triggers` sem bloquear). | `Collider::trigger([0.8, 0.8, 0.8])` |
| `Collider::none()` | Desativa colisão para a entidade. | `set_collider(id, Collider::none());` |
| `set_collider(id, col)` | Anexa ou substitui o `Collider` de uma entidade existente. | `set_collider(player, col);` |
| `collider_of(id) -> Collider` | Consulta o `Collider` atual de uma entidade. | `let c = collider_of(player);` |

### Movimento & Raycast

| Função | Descrição | Exemplo Rápido |
|---|---|---|
| `move_and_slide(id, delta) -> SlideResult` | Move `id` por `delta` (`[f32; 3]` ou `Vec3`), resolvendo sólidos em `X → Z → Y` e coletando triggers. | `let r = move_and_slide(p, vel * dt());` |
| `raycast_world(origin, dir, max_dist, layer_mask) -> Option<RayHit>` | Lança raio contra colliders sólidos que casem com `layer_mask`. | `raycast_world(o, d, 20.0, 0xFF)` |
| `raycast_world_ignoring(origin, dir, max_dist, layer_mask, ignore) -> Option<RayHit>` | Igual a `raycast_world`, ignorando uma entidade (ex.: o próprio jogador). | `raycast_world_ignoring(eye, d, 12.0, 0xFF, p)` |

### Tipos de Retorno (`SlideResult` & `RayHit`)

| Tipo | Campos Principais | Descrição |
|---|---|---|
| `SlideResult` | `grounded: bool`, `hit_ceiling: bool`, `hit_wall: bool`, `triggers: [Option<EntityId>; N]` | Informa contato com chão/teto/parede e lista de triggers atravessados no passo. |
| `RayHit` | `entity: EntityId`, `distance: f32`, `point: [f32; 3]`, `normal: [f32; 3]` | Entidade atingida, distância do raio, ponto exato de impacto e normal da face. |

> **Dica de depuração:** Use `Debug::draw_colliders()` (em [Partículas, Vídeo, Debug & HW](particles-video-debug-hw.md)) para visualizar todos os AABBs ativos em wireframe 3D sobre a cena.

---

> 🔗 **Veja também:** [Mundo 3D](world-and-3d.md) · [Iluminação & Câmera](lights-camera-fog.md) · [Matemática](math.md) · [Índice da API](README.md)
