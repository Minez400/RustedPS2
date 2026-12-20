//! Pure Cookie Clicker simulation state, PS2 upgrades, achievements, combo resonance, golden anomalies, and rebirth.

use core::fmt::Write;
use ps2::prelude::{Rgba32, Rng32, rgb};

use crate::format::{StackStr, ceil_f64, fmt_cubos, pow_f64};

pub const UPGRADE_COUNT: usize = 8;
pub const SHOP_VISIBLE_ROWS: usize = 5;
pub const ACHIEVEMENT_COUNT: usize = 12;
pub const COMBO_DECAY_SECS: f32 = 1.45;
pub const OVERDRIVE_DURATION: f32 = 10.0;
pub const GOLDEN_LIFETIME: f32 = 9.0;
pub const GOLDEN_BONUS_DURATION: f32 = 12.0;
pub const REBIRTH_THRESHOLD: f64 = 100_000.0;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum BuyBulk {
    X1,
    X5,
    X10,
    Max,
}

impl BuyBulk {
    pub fn next(self) -> Self {
        match self {
            Self::X1 => Self::X5,
            Self::X5 => Self::X10,
            Self::X10 => Self::Max,
            Self::Max => Self::X1,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::X1 => "x1",
            Self::X5 => "x5",
            Self::X10 => "x10",
            Self::Max => "MAX",
        }
    }
}

#[derive(Clone, Copy)]
pub struct UpgradeMeta {
    pub name: &'static str,
    pub desc: &'static str,
    pub base_cost: f64,
    pub cost_scale: f64,
    pub rate: f64,
    pub is_click: bool,
    pub color: Rgba32,
}

pub const UPGRADES: [UpgradeMeta; UPGRADE_COUNT] = [
    UpgradeMeta {
        name: "Toque de Cristal",
        desc: "Amplifica cubos por clique",
        base_cost: 15.0,
        cost_scale: 1.32,
        rate: 1.0,
        is_click: true,
        color: rgb(96, 238, 255),
    },
    UpgradeMeta {
        name: "Memory Card 8MB",
        desc: "Bloco de energia azul",
        base_cost: 20.0,
        cost_scale: 1.15,
        rate: 0.6,
        is_click: false,
        color: rgb(72, 160, 255),
    },
    UpgradeMeta {
        name: "Orbe DualShock",
        desc: "Ressonancia cinetica",
        base_cost: 115.0,
        cost_scale: 1.15,
        rate: 3.5,
        is_click: false,
        color: rgb(104, 210, 255),
    },
    UpgradeMeta {
        name: "Barramento IOP",
        desc: "Mineracao em 33 MHz",
        base_cost: 640.0,
        cost_scale: 1.15,
        rate: 16.0,
        is_click: false,
        color: rgb(64, 240, 200),
    },
    UpgradeMeta {
        name: "Unidade VU0",
        desc: "Matriz vetorial rapida",
        base_cost: 3_400.0,
        cost_scale: 1.15,
        rate: 72.0,
        is_click: false,
        color: rgb(110, 140, 255),
    },
    UpgradeMeta {
        name: "Pipeline VU1",
        desc: "Fluxo GIF direto ao GS",
        base_cost: 18_000.0,
        cost_scale: 1.15,
        rate: 340.0,
        is_click: false,
        color: rgb(146, 112, 255),
    },
    UpgradeMeta {
        name: "Emotion 294MHz",
        desc: "Nucleo MIPS 128-bit",
        base_cost: 95_000.0,
        cost_scale: 1.15,
        rate: 1_750.0,
        is_click: false,
        color: rgb(208, 120, 255),
    },
    UpgradeMeta {
        name: "Monolito OSDSYS",
        desc: "Torre eterna do BIOS",
        base_cost: 520_000.0,
        cost_scale: 1.15,
        rate: 9_200.0,
        is_click: false,
        color: rgb(255, 218, 96),
    },
];

#[derive(Clone, Copy)]
pub struct AchievementMeta {
    pub name: &'static str,
    pub hint: &'static str,
}

pub const ACHIEVEMENTS: [AchievementMeta; ACHIEVEMENT_COUNT] = [
    AchievementMeta {
        name: "Primeiro Pulso",
        hint: "Clique 1 vez no cristal",
    },
    AchievementMeta {
        name: "Ritmo Frenetico",
        hint: "Atinja combo 25x",
    },
    AchievementMeta {
        name: "Mestre do Toque",
        hint: "500 cliques totais",
    },
    AchievementMeta {
        name: "Colecionador",
        hint: "25 cristais na matriz",
    },
    AchievementMeta {
        name: "Arquitetura PS2",
        hint: "1 de cada cristal",
    },
    AchievementMeta {
        name: "Cacador Dourado",
        hint: "Capture 3 cubos dourados",
    },
    AchievementMeta {
        name: "Sobrecarga Total",
        hint: "Ative Sobrecarga x3",
    },
    AchievementMeta {
        name: "Energia 10K",
        hint: "10K cubos historicos",
    },
    AchievementMeta {
        name: "Nucleo 1M",
        hint: "1M cubos historicos",
    },
    AchievementMeta {
        name: "Fluxo 1K/s",
        hint: "Alcance 1.0K/s de CPS",
    },
    AchievementMeta {
        name: "Torre do BIOS",
        hint: "Compre 1 Monolito OSDSYS",
    },
    AchievementMeta {
        name: "Renascido",
        hint: "Faca 1 Renascimento",
    },
];

/// Color theme presets matching PlayStation 2 boot and clock crystal aesthetics.
#[derive(Clone, Copy)]
pub struct CrystalTheme {
    pub name: &'static str,
    pub clear: Rgba32,
    pub core: Rgba32,
    pub outer: Rgba32,
    pub accent: Rgba32,
}

pub const THEMES: [CrystalTheme; 4] = [
    CrystalTheme {
        name: "PS2 Classico",
        clear: rgb(4, 8, 22),
        core: rgb(110, 242, 255),
        outer: rgb(52, 136, 255),
        accent: rgb(96, 232, 255),
    },
    CrystalTheme {
        name: "Abismo Safira",
        clear: rgb(3, 10, 28),
        core: rgb(156, 212, 255),
        outer: rgb(44, 96, 238),
        accent: rgb(128, 192, 255),
    },
    CrystalTheme {
        name: "Nebula Violeta",
        clear: rgb(10, 6, 24),
        core: rgb(200, 148, 255),
        outer: rgb(116, 72, 235),
        accent: rgb(210, 132, 255),
    },
    CrystalTheme {
        name: "Aurora Ciano",
        clear: rgb(4, 16, 22),
        core: rgb(118, 255, 224),
        outer: rgb(36, 178, 198),
        accent: rgb(88, 248, 214),
    },
];

pub struct ClickOutcome {
    pub gained: f64,
    pub is_crit: bool,
    pub combo: u32,
    pub overdrive_ready_now: bool,
}

pub enum BonusResult {
    CaughtGolden(f64),
    StartedOverdrive,
    NothingReady,
}

pub struct TickEvents {
    pub golden_spawned: bool,
    pub evolution_up: bool,
    pub new_achievement: Option<usize>,
}

pub struct GameState {
    pub cubos: f64,
    pub run_cubos: f64,
    pub lifetime_cubos: f64,
    pub total_clicks: u32,
    pub golden_caught: u32,
    pub overdrives_used: u32,
    pub rebirth_count: u32,
    pub prestige_stars: u32,
    pub achievements: u16,
    pub best_cps: f64,
    pub last_evolution: usize,
    pub owned: [u32; UPGRADE_COUNT],
    pub selected: usize,
    pub shop_open: bool,
    pub shop_scroll: usize,
    pub buy_bulk: BuyBulk,
    pub combo_count: u32,
    pub best_combo: u32,
    pub combo_timer: f32,
    pub resonance: f32,
    pub overdrive_timer: f32,
    pub golden_active: bool,
    pub golden_timer: f32,
    pub golden_cooldown: f32,
    pub golden_bonus_timer: f32,
    pub play_secs: f32,
    pub cinema_mode: bool,
    pub paused: bool,
    pub pause_tab: usize,
    pub confirm_rebirth: bool,
    pub audio_muted: bool,
    pub theme_idx: usize,
    pub event_msg: StackStr<64>,
    pub event_timer: f32,
    pub event_priority: u8,
}

impl GameState {
    pub fn new() -> Self {
        let mut s = Self {
            cubos: 0.0,
            run_cubos: 0.0,
            lifetime_cubos: 0.0,
            total_clicks: 0,
            golden_caught: 0,
            overdrives_used: 0,
            rebirth_count: 0,
            prestige_stars: 0,
            achievements: 0,
            best_cps: 0.0,
            last_evolution: 0,
            owned: [0; UPGRADE_COUNT],
            selected: 0,
            shop_open: false,
            shop_scroll: 0,
            buy_bulk: BuyBulk::X1,
            combo_count: 0,
            best_combo: 0,
            combo_timer: 0.0,
            resonance: 0.0,
            overdrive_timer: 0.0,
            golden_active: false,
            golden_timer: 0.0,
            golden_cooldown: 22.0,
            golden_bonus_timer: 0.0,
            play_secs: 0.0,
            cinema_mode: false,
            paused: false,
            pause_tab: 0,
            confirm_rebirth: false,
            audio_muted: false,
            theme_idx: 0,
            event_msg: StackStr::new(),
            event_timer: 0.0,
            event_priority: 0,
        };
        s.post_event("Toque [X] no Cubo! Aperte [TRI] para abrir a Loja.", 5.0, 1);
        s
    }

    pub fn move_selection(&mut self, dir: isize) {
        let len = UPGRADE_COUNT as isize;
        let next = ((self.selected as isize) + dir).rem_euclid(len) as usize;
        self.selected = next;
        if self.selected < self.shop_scroll {
            self.shop_scroll = self.selected;
        } else if self.selected >= self.shop_scroll + SHOP_VISIBLE_ROWS {
            self.shop_scroll = self.selected + 1 - SHOP_VISIBLE_ROWS;
        }
    }

    pub fn any_affordable(&self) -> bool {
        let mut i = 0;
        while i < UPGRADE_COUNT {
            if self.can_afford_selected_bulk(i) {
                return true;
            }
            i += 1;
        }
        false
    }

    pub fn post_event(&mut self, msg: &str, secs: f32, priority: u8) {
        if self.event_timer > 0.0 && priority < self.event_priority {
            return;
        }
        self.event_msg.set(msg);
        self.event_timer = secs;
        self.event_priority = priority;
    }

    #[inline]
    pub fn theme(&self) -> CrystalTheme {
        THEMES[self.theme_idx % THEMES.len()]
    }

    #[inline]
    pub fn has_achievement(&self, idx: usize) -> bool {
        idx < ACHIEVEMENT_COUNT && (self.achievements & (1u16 << idx)) != 0
    }

    #[inline]
    pub fn achievement_count(&self) -> u32 {
        self.achievements.count_ones()
    }

    #[inline]
    pub fn achievement_multiplier(&self) -> f64 {
        1.0 + (self.achievement_count() as f64) * 0.05
    }

    #[inline]
    pub fn prestige_multiplier(&self) -> f64 {
        1.0 + (self.prestige_stars as f64) * 0.25
    }

    #[inline]
    pub fn global_multiplier(&self) -> f64 {
        self.prestige_multiplier() * self.achievement_multiplier()
    }

    #[inline]
    pub fn active_event_multiplier(&self) -> f64 {
        let mut m = 1.0;
        if self.overdrive_timer > 0.0 {
            m *= 3.0;
        }
        if self.golden_bonus_timer > 0.0 {
            m *= 7.0;
        }
        m
    }

    #[inline]
    pub fn combo_multiplier(&self) -> f64 {
        if self.combo_count >= 40 {
            2.5
        } else if self.combo_count >= 20 {
            1.75
        } else if self.combo_count >= 8 {
            1.35
        } else {
            1.0
        }
    }

    /// Passive CPS contributed by a single generator building (`1..UPGRADE_COUNT`).
    pub fn upgrade_cps(&self, idx: usize) -> f64 {
        if idx == 0 || idx >= UPGRADE_COUNT {
            return 0.0;
        }
        let count = self.owned[idx];
        if count == 0 {
            return 0.0;
        }
        let milestone = 1.0 + ((count / 10) as f64) * 0.25;
        (count as f64)
            * UPGRADES[idx].rate
            * milestone
            * self.global_multiplier()
            * self.active_event_multiplier()
    }

    /// Base + scaled Cubes Per Second across all generator buildings (`1..UPGRADE_COUNT`).
    pub fn cps(&self) -> f64 {
        let mut total = 0.0;
        let mut i = 1usize;
        while i < UPGRADE_COUNT {
            total += self.upgrade_cps(i);
            i += 1;
        }
        total
    }

    /// Cubes generated per `[X]` click before crit bonus.
    pub fn click_power(&self) -> f64 {
        let lvl = self.owned[0];
        let milestone_mult = 1.0 + ((lvl / 10) as f64) * 0.5;
        let base_click = 1.0 + (lvl as f64) * UPGRADES[0].rate * milestone_mult;
        let cps_synergy = self.cps() * 0.04;
        (base_click * self.global_multiplier() * self.active_event_multiplier() + cps_synergy)
            * self.combo_multiplier()
    }

    /// Geometric cost of buying `qty` units of upgrade `idx`.
    pub fn item_cost(&self, idx: usize, qty: u32) -> f64 {
        let meta = UPGRADES[idx];
        let start = self.owned[idx];
        let mut sum = 0.0;
        let mut k = 0u32;
        while k < qty {
            sum += meta.base_cost * pow_f64(meta.cost_scale, start + k);
            k += 1;
        }
        ceil_f64(sum)
    }

    /// Maximum affordable units of upgrade `idx` (capped at 100 per press).
    pub fn max_affordable(&self, idx: usize) -> u32 {
        let meta = UPGRADES[idx];
        let start = self.owned[idx];
        let mut sum = 0.0;
        let mut qty = 0u32;
        while qty < 100 {
            let next_price = meta.base_cost * pow_f64(meta.cost_scale, start + qty);
            let total = ceil_f64(sum + next_price);
            if total > self.cubos + 1e-6 {
                break;
            }
            sum += next_price;
            qty += 1;
        }
        qty
    }

    /// Resolved purchase quantity for the active `BuyBulk` mode (returns at least 1 for display).
    pub fn effective_buy_qty(&self, idx: usize) -> u32 {
        match self.buy_bulk {
            BuyBulk::X1 => 1,
            BuyBulk::X5 => 5,
            BuyBulk::X10 => 10,
            BuyBulk::Max => self.max_affordable(idx).max(1),
        }
    }

    pub fn can_afford_selected_bulk(&self, idx: usize) -> bool {
        match self.buy_bulk {
            BuyBulk::Max => self.max_affordable(idx) > 0,
            _ => {
                let qty = self.effective_buy_qty(idx);
                self.cubos + 1e-6 >= self.item_cost(idx, qty)
            }
        }
    }

    pub fn next_milestone_progress(&self, idx: usize) -> (u32, u32) {
        let owned = self.owned[idx];
        (owned % 10, ((owned / 10) + 1) * 10)
    }

    pub fn total_owned(&self) -> u32 {
        let mut sum = 0u32;
        for &c in &self.owned {
            sum = sum.saturating_add(c);
        }
        sum
    }

    fn all_upgrades_owned(&self) -> bool {
        for &c in &self.owned {
            if c == 0 {
                return false;
            }
        }
        true
    }

    /// Attempts to purchase `self.buy_bulk` of `self.selected`. Returns amount bought (`0` if unaffordable).
    pub fn buy_selected(&mut self) -> u32 {
        let idx = self.selected;
        let qty = match self.buy_bulk {
            BuyBulk::Max => self.max_affordable(idx),
            _ => self.effective_buy_qty(idx),
        };
        if qty == 0 {
            self.post_event("Cubos insuficientes para este cristal!", 1.8, 0);
            return 0;
        }
        let cost = self.item_cost(idx, qty);
        if self.cubos + 1e-6 < cost {
            self.post_event("Cubos insuficientes para este cristal!", 1.8, 0);
            return 0;
        }
        self.cubos = (self.cubos - cost).max(0.0);
        let prev_tier = self.owned[idx] / 10;
        self.owned[idx] = self.owned[idx].saturating_add(qty);
        let new_tier = self.owned[idx] / 10;

        self.event_msg.clear();
        if new_tier > prev_tier {
            let bonus = if idx == 0 { "+50%" } else { "+25%" };
            let _ = write!(
                self.event_msg,
                "MARCO x{}! {} ({} sinergia)",
                new_tier * 10,
                UPGRADES[idx].name,
                bonus
            );
            self.event_timer = 3.8;
            self.event_priority = 2;
        } else {
            let _ = write!(
                self.event_msg,
                "Adquirido: {} x{} (Total: {})",
                UPGRADES[idx].name, qty, self.owned[idx]
            );
            self.event_timer = 2.8;
            self.event_priority = 1;
        }
        qty
    }

    pub fn register_click(&mut self, rng: &mut Rng32) -> ClickOutcome {
        self.total_clicks = self.total_clicks.saturating_add(1);
        self.combo_count = self.combo_count.saturating_add(1);
        if self.combo_count > self.best_combo {
            self.best_combo = self.combo_count;
        }
        self.combo_timer = COMBO_DECAY_SECS;

        let was_full = self.resonance >= 1.0;
        if self.overdrive_timer <= 0.0 {
            self.resonance = (self.resonance + 0.045).min(1.0);
        }
        let overdrive_ready_now = !was_full && self.resonance >= 1.0;

        let is_crit = (rng.next_u32() % 100) < 12;
        let crit_mult = if is_crit { 2.5 } else { 1.0 };
        let gained = self.click_power() * crit_mult;
        self.cubos += gained;
        self.run_cubos += gained;
        self.lifetime_cubos += gained;

        if overdrive_ready_now {
            self.post_event("RESSONANCIA 100%! Aperte [SQ] p/ Sobrecarga x3!", 4.0, 2);
        }

        ClickOutcome {
            gained,
            is_crit,
            combo: self.combo_count,
            overdrive_ready_now,
        }
    }

    pub fn trigger_bonus(&mut self) -> BonusResult {
        if self.golden_active {
            self.golden_active = false;
            self.golden_timer = 0.0;
            self.golden_caught = self.golden_caught.saturating_add(1);
            self.golden_bonus_timer = GOLDEN_BONUS_DURATION;
            let burst = (self.cps() * 25.0 + self.click_power() * 20.0).max(75.0);
            self.cubos += burst;
            self.run_cubos += burst;
            self.lifetime_cubos += burst;

            let f = fmt_cubos(burst);
            self.event_msg.clear();
            let _ = write!(
                self.event_msg,
                "CUBO DOURADO! +{} cubos e Frenesi x7 (12s)!",
                f.as_str()
            );
            self.event_timer = 5.0;
            self.event_priority = 3;
            return BonusResult::CaughtGolden(burst);
        }

        if self.resonance >= 1.0 && self.overdrive_timer <= 0.0 {
            self.resonance = 0.0;
            self.overdrive_timer = OVERDRIVE_DURATION;
            self.overdrives_used = self.overdrives_used.saturating_add(1);
            self.post_event("SOBRECARGA PS2 ATIVA! Producao x3 por 10s!", 4.5, 3);
            return BonusResult::StartedOverdrive;
        }

        BonusResult::NothingReady
    }

    pub fn pending_rebirth_stars(&self) -> u32 {
        if self.run_cubos < REBIRTH_THRESHOLD {
            return 0;
        }
        let mut stars = 1u32;
        let mut req = REBIRTH_THRESHOLD * 2.5;
        while self.run_cubos >= req && stars < 50 {
            stars += 1;
            req *= 2.5;
        }
        stars
    }

    pub fn rebirth(&mut self) -> u32 {
        let earned = self.pending_rebirth_stars();
        if earned == 0 {
            return 0;
        }
        self.prestige_stars = self.prestige_stars.saturating_add(earned);
        self.rebirth_count = self.rebirth_count.saturating_add(1);
        self.cubos = 0.0;
        self.run_cubos = 0.0;
        self.last_evolution = 0;
        self.owned = [0; UPGRADE_COUNT];
        self.combo_count = 0;
        self.combo_timer = 0.0;
        self.resonance = 0.0;
        self.overdrive_timer = 0.0;
        self.golden_active = false;
        self.golden_timer = 0.0;
        self.golden_bonus_timer = 0.0;
        self.shop_open = false;
        self.confirm_rebirth = false;
        self.paused = false;

        self.event_msg.clear();
        let _ = write!(
            self.event_msg,
            "RENASCIMENTO! +{} Estrela(s)-Mae (+25% cada)!",
            earned
        );
        self.event_timer = 5.0;
        self.event_priority = 4;
        earned
    }

    pub fn evolution_tier(&self) -> usize {
        let t = self.run_cubos;
        if t >= 10_000_000.0 {
            5
        } else if t >= 1_000_000.0 {
            4
        } else if t >= 100_000.0 {
            3
        } else if t >= 10_000.0 {
            2
        } else if t >= 800.0 {
            1
        } else {
            0
        }
    }

    pub fn evolution_name(&self) -> &'static str {
        match self.evolution_tier() {
            5 => "VI: Singularidade OSDSYS",
            4 => "V: Monolito Eterno",
            3 => "IV: Nucleo Emotion 128",
            2 => "III: Matriz Vectorial VU",
            1 => "II: Cristal de Boot PS2",
            _ => "I: Fragmento Inicial",
        }
    }

    fn check_achievements(&mut self) -> Option<usize> {
        let current_cps = self.cps();
        if current_cps > self.best_cps {
            self.best_cps = current_cps;
        }
        let conditions: [bool; ACHIEVEMENT_COUNT] = [
            self.total_clicks >= 1,
            self.best_combo >= 25,
            self.total_clicks >= 500,
            self.total_owned() >= 25,
            self.all_upgrades_owned(),
            self.golden_caught >= 3,
            self.overdrives_used >= 1,
            self.lifetime_cubos >= 10_000.0,
            self.lifetime_cubos >= 1_000_000.0,
            self.best_cps >= 1_000.0,
            self.owned[UPGRADE_COUNT - 1] >= 1,
            self.rebirth_count >= 1,
        ];

        let mut newly_unlocked = None;
        let mut i = 0;
        while i < ACHIEVEMENT_COUNT {
            if conditions[i] && !self.has_achievement(i) {
                self.achievements |= 1u16 << i;
                if newly_unlocked.is_none() {
                    newly_unlocked = Some(i);
                }
            }
            i += 1;
        }

        if let Some(idx) = newly_unlocked {
            self.event_msg.clear();
            let _ = write!(
                self.event_msg,
                "CONQUISTA: {} (+5% Global!)",
                ACHIEVEMENTS[idx].name
            );
            self.event_timer = 4.6;
            self.event_priority = 4;
        }
        newly_unlocked
    }

    pub fn tick(&mut self, dt: f32, rng: &mut Rng32) -> TickEvents {
        let mut events = TickEvents {
            golden_spawned: false,
            evolution_up: false,
            new_achievement: None,
        };
        if self.paused {
            events.new_achievement = self.check_achievements();
            return events;
        }
        self.play_secs += dt;

        let passive = self.cps() * (dt as f64);
        self.cubos += passive;
        self.run_cubos += passive;
        self.lifetime_cubos += passive;

        if self.combo_timer > 0.0 {
            self.combo_timer = (self.combo_timer - dt).max(0.0);
            if self.combo_timer == 0.0 {
                self.combo_count = 0;
            }
        }
        if self.overdrive_timer > 0.0 {
            self.overdrive_timer = (self.overdrive_timer - dt).max(0.0);
        } else if self.combo_count == 0 && self.resonance > 0.0 && self.resonance < 1.0 {
            self.resonance = (self.resonance - dt * 0.035).max(0.0);
        }
        if self.golden_bonus_timer > 0.0 {
            self.golden_bonus_timer = (self.golden_bonus_timer - dt).max(0.0);
        }
        if self.event_timer > 0.0 {
            self.event_timer = (self.event_timer - dt).max(0.0);
            if self.event_timer == 0.0 {
                self.event_priority = 0;
            }
        }

        if self.golden_active {
            self.golden_timer = (self.golden_timer - dt).max(0.0);
            if self.golden_timer == 0.0 {
                self.golden_active = false;
                self.post_event("O Cubo Dourado desapareceu na neblina...", 2.8, 1);
            }
        } else {
            self.golden_cooldown -= dt;
            if self.golden_cooldown <= 0.0 {
                self.golden_active = true;
                self.golden_timer = GOLDEN_LIFETIME;
                self.golden_cooldown = 26.0 + rng.next_f32() * 14.0;
                events.golden_spawned = true;
                self.post_event("CUBO DOURADO DETECTADO! Aperte [SQ]!", 5.0, 3);
            }
        }

        let evo = self.evolution_tier();
        if evo > self.last_evolution {
            self.last_evolution = evo;
            events.evolution_up = true;
            self.event_msg.clear();
            let _ = write!(self.event_msg, "EVOLUCAO: {}!", self.evolution_name());
            self.event_timer = 5.0;
            self.event_priority = 4;
        }

        events.new_achievement = self.check_achievements();
        events
    }
}
