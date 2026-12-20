# 📐 Matemática & Geometria (`ps2::math`)

`🌍 No prelude` (`use ps2::prelude::*;`) · Também disponível em `use ps2::math::*;`

Tipos vetoriais, quatérnios, matrizes alinhadas a 16 bytes (VU0/VU1), retângulos de layout UI, PRNG rápido e funções trigonométricas **`f32` puras** — nunca promovem para `f64`, evitando traps lentos de software-float no Emotion Engine (MIPS R5900).

---

## 💡 Quando Usar

- Qualquer cálculo de posição, direção, rotação, interpolação ou câmera em 2D/3D.
- Suavização independente de framerate (`damp`, `lerp`, `lerp_angle`) e resposta de analógico (`analog_curve`).
- Dividir telas de HUD/menu sem contas manuais de pixels (`Rect::split_*`, `inset`, `centered_in`).
- Gerar números aleatórios determinísticos sem `std` (`Rng32`).

---

## 🎯 Exemplo de Uso

```rust
use ps2::prelude::*;

// Movimento suavizado independente de FPS
let target = Vec3::new(4.0, 1.0, -2.0);
let pos = Vec3::new(0.0, 1.0, 0.0).lerp(target, 1.0 - exp_neg(8.0 * dt()));

// Curva exponencial com deadzone para o analógico do DualShock 2
let stick = Vec2::new(pad(0).stick_x(), pad(0).stick_y());
let curved = analog_curve(stick, 0.18, 2.0);

// Layout de HUD sem contas manuais
let screen = Rect::new(0.0, 0.0, 640.0, 448.0).inset(16.0);
let (top_bar, body) = screen.split_top(48.0);
let modal = Rect::new(0.0, 0.0, 320.0, 180.0).centered_in(body);

// PRNG determinístico
let mut rng = Rng32::new(0x1337_CAFE);
let spawn_x = rng.range_f32(-6.0, 6.0);
```

---

## 📖 Referência da API

### Vetores, Quatérnios, Matrizes e Frustum

| Tipo | Constantes & Campos | Métodos Principais |
|---|---|---|
| `Vec2` | `x, y`, `ZERO`, `ONE`, `X`, `Y` | `+`, `-`, `* f32`, `f32 * v`, `/`, `dot`, `length`, `length_sq`, `normalize`, `lerp`, `From<[f32; 2]>` |
| `Vec3` | `x, y, z`, `ZERO`, `ONE`, `X`, `Y`, `Z` | `+`, `-`, `* f32`, `f32 * v`, `/`, `dot`, `cross`, `distance`, `length`, `normalize`, `lerp`, `From<[f32; 3]>` |
| `Quat` | `w, x, y, z`, `IDENTITY` | `from_axis_angle`, `from_euler`, `to_mat4`, `conjugate`, `normalize`, `rotate_vec3`, `rotate_vec4`, `nlerp`, `q1 * q2` |
| `Vec4` | Alinhado a 16 bytes (VU0/VU1) | Operações homogêneas 4D (`x, y, z, w`), multiplicação com `Mat4`. |
| `Mat4` | Alinhado a 16 bytes (VU0/VU1) | `IDENTITY`, `from_trs_euler`, `mul_mat4`, `mul_vec4`, `transform_normal3`. |
| `Frustum` | 6 planos de recorte | `Frustum::from_mvp(mvp)` e testes de visibilidade contra esfera/AABB. |

### Funções Rápidas COP1 (`f32`)

| Função | Descrição | Exemplo Rápido |
|---|---|---|
| `sqrt(x)` / `rsqrt(x)` | Raiz quadrada e inverso `1 / sqrt(x)` com proteção contra subnormais e `NaN`. | `let inv = rsqrt(len_sq);` |
| `sin(rad)` / `cos(rad)` / `tan(rad)` / `atan2(y, x)` | Trigonometria `f32` pura sem `libm`. | `let yaw = atan2(dz, dx);` |
| `abs(x)` / `exp_neg(x)` | Valor absoluto e $e^{-x}$ rápido para decaimento exponencial. | `let k = exp_neg(6.0 * dt());` |
| `lerp(a, b, t)` / `lerp_angle(a, b, t)` | Interpolação linear e angular pelo menor arco em $O(1)$. | `let a = lerp_angle(cur, dst, 0.15);` |
| `damp(current, target, lambda, dt)` | Suavização frame-rate independent (`1 - exp(-lambda * dt)`). | `let v = damp(v, target, 10.0, dt());` |
| `analog_curve(stick, deadzone, exponent)` | Deadzone radial + curva exponencial (`1.0..=3.0`) para analógicos. | `let mv = analog_curve(s, 0.15, 2.0);` |

### `Rect` (Layout 2D/HUD) & `Rng32` (PRNG)

| Função / Método | Descrição | Exemplo Rápido |
|---|---|---|
| `Rect::new(x, y, w, h)` | Cria retângulo de layout/hit-test 2D. | `let r = Rect::new(0.0, 0.0, 640.0, 448.0);` |
| `.inset(pad)` / `.centered_in(parent)` | Aplica margem interna ou centraliza dentro de outro `Rect`. | `box_r.centered_in(screen)` |
| `.split_top(h)` / `.split_bottom(h)` / `.split_left(w)` / `.split_right(w)` | Divide o retângulo em duas fatias sem sobreposição. | `let (hdr, rest) = screen.split_top(40.0);` |
| `.contains(px, py)` / `.intersects(other)` | Testa ponto dentro do retângulo ou interseção entre dois `Rect`s. | `if btn.contains(mx, my) { ... }` |
| `Rng32::new(seed)` | Cria gerador XorShift32 determinístico zero-alloc. | `let mut rng = Rng32::new(42);` |
| `rng.next_u32()` / `rng.next_f32()` / `rng.range_i32(lo, hi)` / `rng.range_f32(lo, hi)` | Gera inteiros, floats em `[0, 1)` ou valores em intervalos fechados/abertos. | `let n = rng.range_i32(0, 10);` |

> **Dica:** Todas as funções 3D da fachada (`Entity::*`, `set_pos`, `set_camera`, `move_and_slide`, `raycast_world`, `FollowCamera::update`) aceitam tanto `[f32; 3]` quanto `Vec3`.

---

> 🔗 **Veja também:** [Mundo 3D](world-and-3d.md) · [Física 3D](physics.md) · [Desenho 2D](draw-2d.md) · [Índice da API](README.md)
