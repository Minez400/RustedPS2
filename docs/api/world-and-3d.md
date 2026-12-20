# 🧊 Mundo 3D, Entidades & VU1 (`ps2::render3d`)

`🌍 No prelude` (`use ps2::prelude::*;`) · Avançado: `use ps2::render3d::*;` · `use ps2::raw::vu::vu1_asm::*;`

Motor 3D completo sobre o pipeline **EE → VIF1 → VU1 → GS** com builder fluente `Entity` (single-lock), primitivas geométricas zero-alloc, materiais, malhas `.ps2mesh` cozidas de `.obj`, grafo hierárquico `SceneGraph` e assembler VLIW para microcódigo customizado na VU1.

---

## 💡 Quando Usar

- Criar jogos 3D completos no PS2 com cubos, caixas, planos, cilindros, esferas e modelos `.obj`.
- Atualizar dezenas de entidades por frame com mínimo custo de lock (`Entity` + `EntityExt::update`).
- Controlar materiais (`Solid`, `Textured`, `Emissive`, `Wireframe`), transparência ordenada e malhas hierárquicas (`SceneGraph`).
- Escrever microprogramas VU1 customizados em Rust sem assembler externo (`VuProgramBuilder`).

---

## 🎯 Exemplo de Uso

```rust
#![no_std]
#![no_main]

use ps2::prelude::*;

#[ps2::main(resolution = "640x448p")]
fn main() {
    let tex = load_image("crate.png");

    // Cria entidades em um único lock com builder fluente
    let _floor = Entity::plane([0.0, 0.0, 0.0], [16.0, 16.0])
        .tint(rgb(50, 70, 100))
        .collider(Collider::solid_box([16.0, 0.5, 16.0]))
        .spawn();

    let hero = Entity::cube([0.0, 1.0, 0.0], 0.6)
        .material(Material::Textured(tex))
        .cast_shadow(true)
        .spawn();

    set_camera([0.0, 4.0, 7.0], [0.0, 1.0, 0.0]);
    set_auto_sort_transparency(true);

    let mut angle = 0.0_f32;
    while next_frame() {
        angle += dt() * 1.4;
        hero.update(|e| {
            e.rot([0.0, angle, 0.0]);
        });
        draw_scene();
    }
}
```

---

## 📖 Referência da API

### Builder Fluente `Entity` (single-lock)

Todas as coordenadas aceitam `impl Into<[f32; 3]>` (`[x, y, z]` ou `Vec3`).

| Função / Método | Descrição | Exemplo Rápido |
|---|---|---|
| `Entity::cube(pos, half_scale)` | Inicia um cubo uniforme centrado em `pos` com metade da aresta `half_scale`. | `Entity::cube([0.0, 1.0, 0.0], 0.5).spawn()` |
| `Entity::box_mesh(pos, size)` | Inicia uma caixa com dimensões totais `[largura, altura, profundidade]`. | `Entity::box_mesh(p, [2.0, 0.5, 2.0]).spawn()` |
| `Entity::plane(pos, size_xz)` | Inicia um plano horizontal (`+Y`) com dimensões `[largura_x, prof_z]`. | `Entity::plane([0.0, 0.0, 0.0], [12.0, 12.0])` |
| `Entity::cylinder(pos, radius, height)` | Inicia um cilindro vertical zero-alloc com normais e UVs. | `Entity::cylinder(p, 0.4, 2.0).spawn()` |
| `Entity::sphere(pos, radius)` | Inicia uma esfera UV zero-alloc pronta para Gouraud ou textura. | `Entity::sphere(p, 0.5).tint(YELLOW).spawn()` |
| `Entity::primitive(pos, scale_xyz, kind)` | Inicia qualquer `PrimitiveKind` com half-extents explícitos. | `Entity::primitive(p, [1.0; 3], PrimitiveKind::Cube)` |
| `.rot(rot)` / `.scale(s)` / `.scale_xyz(s)` | Define rotação Euler (rad) e escala uniforme ou não-uniforme. | `.rot([0.0, yaw, 0.0]).scale_xyz([1.0, 2.0, 1.0])` |
| `.tint(color)` / `.material(mat)` | Define cor de modulação e `Material` (`Solid`, `Textured`, `Emissive`, `Wireframe`, `DefaultTile`). | `.tint(CYAN).material(Material::Emissive)` |
| `.tex_function(tf)` / `.cast_shadow(bool)` | Ajusta `TexFunction` do GS e habilita projeção de sombra planar. | `.cast_shadow(true)` |
| `.collider(col)` / `.layer(u8)` / `.visible(bool)` | Anexa `Collider` AABB, camada de física/colisão e visibilidade inicial. | `.collider(Collider::solid_box([1.0; 3]))` |
| `.spawn() -> EntityId` / `.try_spawn() -> Option<EntityId>` | Registra a entidade no mundo (`World<128>`) em um único lock. | `let id = Entity::cube(p, 0.5).spawn();` |

### `EntityExt` (métodos diretos em `EntityId`)

| Método | Descrição | Exemplo Rápido |
|---|---|---|
| `id.update(\|e\| ...)` | Atualiza múltiplos campos (`pos`, `rot`, `scale`, `scale_xyz`, `tint`, `material`, `visible`, `cast_shadow`, `collider`) em um único lock. | `id.update(\|e\| { e.pos(p).rot(r); });` |
| `id.pos() -> [f32; 3]` / `id.set_pos(p)` | Lê ou altera a posição 3D da entidade. | `id.set_pos(Vec3::new(1.0, 0.0, 0.0));` |
| `id.set_rot(r)` / `id.set_scale(s)` / `id.set_scale_xyz(s)` | Altera rotação Euler e escala uniforme/por eixo. | `id.set_rot([0.0, yaw, 0.0]);` |
| `id.set_tint(c)` / `id.set_material(m)` / `id.set_visible(v)` | Atualiza cor, material ou visibilidade. | `id.set_visible(false);` |
| `id.is_alive() -> bool` / `id.despawn()` | Verifica se o handle ainda é válido ou remove a entidade do mundo. | `if id.is_alive() { id.despawn(); }` |

### Funções de Mundo, Cena e Modelos `.obj`

| Função | Descrição | Exemplo Rápido |
|---|---|---|
| `draw_scene()` | Renderiza todas as entidades visíveis do mundo 3D (com cache de matrizes). | `draw_scene();` |
| `set_auto_sort_transparency(bool)` | Renderiza em 3 passes: Opacos (`ZMSK=0`) → Sombras (`ZMSK=1`) → Translúcidos back-to-front. | `set_auto_sort_transparency(true);` |
| `spawn_cube` / `spawn_colored_cube` / `spawn_box` / `spawn_plane` / `spawn_cylinder` / `spawn_sphere` / `spawn_primitive` | Atalhos funcionais de spawn (também há versões `try_spawn_*`). | `let id = spawn_box(p, [2.0, 1.0, 2.0], WHITE);` |
| `despawn(id)` / `is_alive(id)` / `clear_world()` / `entity_count()` | Remove entidade, testa validade, limpa cena inteira ou conta entidades ativas. | `clear_world();` |
| `set_pos` / `move_by` / `get_pos` / `set_rot` / `rotate` / `get_rot` | Transformações espaciais por `EntityId`. | `rotate(id, 0.0, dt(), 0.0);` |
| `set_scale` / `set_scale_xyz` / `get_scale_xyz` / `set_tint` / `set_material` / `set_tex_function` / `set_visible` | Altera escala, cor, material e visibilidade por `EntityId`. | `set_material(id, Material::Wireframe);` |
| `entities_overlap(a, b) -> bool` | Teste rápido de sobreposição AABB entre duas entidades. | `if entities_overlap(player, coin) { ... }` |
| `load_model("ship.obj") -> MeshHandle` (`try_load_model`) | Carrega malha `.ps2mesh` cozida automaticamente de `assets/` no `data.rpak`. | `let ship = load_model("ship.obj");` |
| `draw_model(mesh, pos, rot, scale)` | Desenha uma malha `.ps2mesh` imediatamente no frame atual. | `draw_model(ship, [0.0; 3], [0.0, y, 0.0], 1.0);` |

### Grafo Hierárquico (`SceneGraph`), `Render3d` e `VuProgramBuilder`

| Tipo / Método | Descrição | Exemplo Rápido |
|---|---|---|
| `SceneGraph::<N>::new()` | Grafo pai → filho sem recursão (`spawn_root`, `spawn_child`, `set_local_transform`, `update_world_matrices`, `world_matrix`). | `let t = graph.spawn_child(root, tr)?;` |
| `VertexList::<N>` | Buffer imediato de `ImmediateVertex` sem alocação dinâmica. | `let mut verts = VertexList::<128>::new();` |
| `Render3d::submit_vu1_batch(consts, verts, prim_bits)` | Submete um batch customizado direto ao microprograma `vu1_shader3d` na VU1. | `Render3d::submit_vu1_batch(&c, &v, prim);` |
| `VuProgramBuilder::<N>` | Assembler VLIW 64-bit (`push(upper::..., lower::...)`, `nop_e_nop`, `nop_nop`, `append_mpg_chain`). | `prog.push(upper::add(Dest::XYZW, Vf(3), Vf(1), Vf(2)), lower::nop());` |

---

> 🔗 **Veja também:** [Iluminação, Câmera & Fog](lights-camera-fog.md) · [Física 3D AABB](physics.md) · [Matemática](math.md) · [Índice da API](README.md)
