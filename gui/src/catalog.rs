//! Built-in visual Crosshair Gallery catalog for BesoOptics Studio.
//!
//! Each item builds a `SandboxConfig` that can be previewed live in 3D, applied
//! directly to Red Dots / Holos or 3D Scopes, bookmarked to Saved, or opened in Designer.

use crate::sandbox::{ArmsMode, RingMode, SandboxConfig, SandboxTemplate};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CatalogCategory {
    All,
    Pro,
    Tactical,
    Dots,
    Holo,
    Bdc,
}

impl CatalogCategory {
    pub const ALL: [CatalogCategory; 6] = [
        CatalogCategory::All,
        CatalogCategory::Pro,
        CatalogCategory::Tactical,
        CatalogCategory::Dots,
        CatalogCategory::Holo,
        CatalogCategory::Bdc,
    ];

    pub fn label(self) -> &'static str {
        match self {
            CatalogCategory::All => "All",
            CatalogCategory::Pro => "Top Pro",
            CatalogCategory::Tactical => "Tactical",
            CatalogCategory::Dots => "Dots",
            CatalogCategory::Holo => "Holo Rings",
            CatalogCategory::Bdc => "Bullet Drop",
        }
    }
}

#[derive(Debug, Clone)]
pub struct CatalogItem {
    pub id: &'static str,
    pub name: &'static str,
    pub category: CatalogCategory,
    pub cfg: SandboxConfig,
}

fn base(color: [u8; 3]) -> SandboxConfig {
    let mut c = SandboxConfig::from_template(SandboxTemplate::BlankDraw);
    c.color = color;
    c.brightness = 1.15;
    c.optic_scale = 1.0;
    c.dark_outline = true;
    c
}

pub fn build_catalog() -> Vec<CatalogItem> {
    let mut items = Vec::with_capacity(24);

    // 1. Pro Green Classic
    {
        let mut c = base([24, 255, 72]);
        c.arms_mode = ArmsMode::Cross4;
        c.arm_length = 14.0;
        c.arm_gap = 5.0;
        c.arm_thickness = 2.0;
        items.push(CatalogItem { id: "pro_green", name: "Pro Green", category: CatalogCategory::Pro, cfg: c });
    }
    // 2. Crimson Micro Cross
    {
        let mut c = base([255, 32, 32]);
        c.arms_mode = ArmsMode::Cross4;
        c.arm_length = 11.0;
        c.arm_gap = 4.0;
        c.arm_thickness = 1.6;
        items.push(CatalogItem { id: "crimson_micro", name: "Crimson Micro", category: CatalogCategory::Pro, cfg: c });
    }
    // 3. Cyan Box Cross
    {
        let mut c = base([20, 232, 255]);
        c.arms_mode = ArmsMode::Cross4;
        c.arm_length = 9.0;
        c.arm_gap = 4.5;
        c.arm_thickness = 3.2;
        items.push(CatalogItem { id: "cyan_chunky", name: "Cyan Block", category: CatalogCategory::Pro, cfg: c });
    }
    // 4. Pure White Plus
    {
        let mut c = base([250, 252, 255]);
        c.arms_mode = ArmsMode::Cross4;
        c.arm_length = 13.0;
        c.arm_gap = 0.0;
        c.arm_thickness = 1.8;
        items.push(CatalogItem { id: "white_plus", name: "Clean Plus", category: CatalogCategory::Pro, cfg: c });
    }
    // 5. Pro T-Post Cyan
    {
        let mut c = base([20, 232, 255]);
        c.arms_mode = ArmsMode::TPost;
        c.arm_length = 15.0;
        c.arm_gap = 5.5;
        c.arm_thickness = 1.9;
        c.dot_enabled = true;
        c.dot_radius = 1.8;
        items.push(CatalogItem { id: "pro_tpost", name: "Pro T-Post", category: CatalogCategory::Pro, cfg: c });
    }
    // 6. Vice Rose Taper
    {
        let mut c = base([255, 71, 133]);
        c.arms_mode = ArmsMode::Cross4;
        c.arm_length = 18.0;
        c.arm_gap = 6.0;
        c.arm_thickness = 2.1;
        c.arm_taper = true;
        c.dot_enabled = true;
        c.dot_radius = 1.6;
        items.push(CatalogItem { id: "vice_taper", name: "Vice Needle", category: CatalogCategory::Pro, cfg: c });
    }
    // 7. Neon Dot 2MOA
    {
        let mut c = base([24, 255, 72]);
        c.dot_enabled = true;
        c.dot_radius = 2.4;
        items.push(CatalogItem { id: "dot_green_2moa", name: "2 MOA Green", category: CatalogCategory::Dots, cfg: c });
    }
    // 8. Crimson Red Dot
    {
        let mut c = base([255, 24, 24]);
        c.dot_enabled = true;
        c.dot_radius = 3.2;
        items.push(CatalogItem { id: "dot_red_3moa", name: "3 MOA Red", category: CatalogCategory::Dots, cfg: c });
    }
    // 9. White Pinpoint
    {
        let mut c = base([250, 252, 255]);
        c.dot_enabled = true;
        c.dot_radius = 1.9;
        items.push(CatalogItem { id: "dot_white_pin", name: "Pinpoint White", category: CatalogCategory::Dots, cfg: c });
    }
    // 10. Hollow Cyan O-Dot
    {
        let mut c = base([20, 232, 255]);
        c.dot_enabled = true;
        c.dot_hollow = true;
        c.dot_radius = 5.5;
        c.dot_thickness = 1.6;
        items.push(CatalogItem { id: "dot_hollow_cyan", name: "Hollow Cyan", category: CatalogCategory::Dots, cfg: c });
    }
    // 11. Amber Halo Dot
    {
        let mut c = base([255, 192, 24]);
        c.dot_enabled = true;
        c.dot_hollow = true;
        c.dot_radius = 7.5;
        c.dot_thickness = 1.5;
        c.arms_mode = ArmsMode::Cross4;
        c.arm_length = 4.5;
        c.arm_gap = 9.0;
        c.arm_thickness = 1.5;
        items.push(CatalogItem { id: "dot_amber_halo", name: "Amber Halo", category: CatalogCategory::Dots, cfg: c });
    }
    // 12. EOTech Classic Red
    {
        let mut c = base([255, 28, 28]);
        c.dot_enabled = true;
        c.dot_radius = 2.0;
        c.ring_mode = RingMode::FullCircle;
        c.ring_radius = 26.0;
        c.ring_thickness = 1.7;
        c.arms_mode = ArmsMode::Cross4;
        c.arm_length = 6.5;
        c.arm_gap = 25.5;
        c.arm_thickness = 1.8;
        items.push(CatalogItem { id: "holo_eotech_red", name: "EOTech Red", category: CatalogCategory::Holo, cfg: c });
    }
    // 13. EOTech Green NVG
    {
        let mut c = base([24, 255, 72]);
        c.dot_enabled = true;
        c.dot_radius = 2.0;
        c.ring_mode = RingMode::FullCircle;
        c.ring_radius = 25.0;
        c.ring_thickness = 1.6;
        c.arms_mode = ArmsMode::Cross4;
        c.arm_length = 6.0;
        c.arm_gap = 24.5;
        c.arm_thickness = 1.7;
        items.push(CatalogItem { id: "holo_eotech_grn", name: "EOTech Green", category: CatalogCategory::Holo, cfg: c });
    }
    // 14. Quad Arcs Cyber
    {
        let mut c = base([20, 232, 255]);
        c.dot_enabled = true;
        c.dot_radius = 2.1;
        c.ring_mode = RingMode::QuadArcs;
        c.ring_radius = 23.0;
        c.ring_thickness = 2.0;
        c.ring_gap_deg = 28.0;
        items.push(CatalogItem { id: "holo_quad_cyan", name: "Quad Arcs", category: CatalogCategory::Holo, cfg: c });
    }
    // 15. Corner Bracket Box
    {
        let mut c = base([255, 71, 133]);
        c.dot_enabled = true;
        c.dot_radius = 2.0;
        c.ring_mode = RingMode::CornerBox;
        c.ring_radius = 22.0;
        c.ring_thickness = 1.9;
        items.push(CatalogItem { id: "holo_corner_box", name: "Bracket Box", category: CatalogCategory::Holo, cfg: c });
    }
    // 16. CQB Double Ring
    {
        let mut c = base([255, 192, 24]);
        c.dot_enabled = true;
        c.dot_hollow = true;
        c.dot_radius = 5.0;
        c.dot_thickness = 1.4;
        c.ring_mode = RingMode::QuadArcs;
        c.ring_radius = 26.0;
        c.ring_thickness = 1.8;
        c.ring_gap_deg = 36.0;
        items.push(CatalogItem { id: "holo_cqb_gold", name: "CQB Gold", category: CatalogCategory::Holo, cfg: c });
    }
    // 17. Tactical X-Blade
    {
        let mut c = base([250, 252, 255]);
        c.arms_mode = ArmsMode::DiagonalX;
        c.arm_length = 14.0;
        c.arm_gap = 6.0;
        c.arm_thickness = 1.8;
        c.arm_taper = true;
        c.dot_enabled = true;
        c.dot_radius = 1.8;
        items.push(CatalogItem { id: "tac_x_blade", name: "X-Blade", category: CatalogCategory::Tactical, cfg: c });
    }
    // 18. Diagonal Neon X
    {
        let mut c = base([255, 71, 133]);
        c.arms_mode = ArmsMode::DiagonalX;
        c.arm_length = 12.0;
        c.arm_gap = 5.0;
        c.arm_thickness = 2.4;
        items.push(CatalogItem { id: "tac_neon_x", name: "Neon X", category: CatalogCategory::Tactical, cfg: c });
    }
    // 19. Chevron Apex
    {
        let mut c = base([24, 255, 72]);
        c.chevron_enabled = true;
        c.chevron_size = 13.0;
        c.chevron_thickness = 2.0;
        c.ring_mode = RingMode::QuadArcs;
        c.ring_radius = 25.0;
        c.ring_thickness = 1.6;
        c.ring_gap_deg = 38.0;
        items.push(CatalogItem { id: "tac_chevron_apex", name: "Chevron Apex", category: CatalogCategory::Tactical, cfg: c });
    }
    // 20. Hunter T-Arc
    {
        let mut c = base([255, 192, 24]);
        c.arms_mode = ArmsMode::TPost;
        c.arm_length = 16.0;
        c.arm_gap = 7.0;
        c.arm_thickness = 1.8;
        c.ring_mode = RingMode::FullCircle;
        c.ring_radius = 24.0;
        c.ring_thickness = 1.4;
        c.dot_enabled = true;
        c.dot_radius = 1.8;
        items.push(CatalogItem { id: "tac_hunter_t", name: "Hunter Ring", category: CatalogCategory::Tactical, cfg: c });
    }
    // 21. ACOG Chevron BDC
    {
        let mut c = base([255, 32, 32]);
        c.chevron_enabled = true;
        c.chevron_size = 12.0;
        c.chevron_thickness = 1.9;
        c.bdc_dots = 3;
        c.bdc_spacing = 7.5;
        items.push(CatalogItem { id: "bdc_acog_red", name: "ACOG Drop", category: CatalogCategory::Bdc, cfg: c });
    }
    // 22. Long-Range Marksman BDC
    {
        let mut c = base([24, 255, 72]);
        c.arms_mode = ArmsMode::TPost;
        c.arm_length = 22.0;
        c.arm_gap = 5.0;
        c.arm_thickness = 1.5;
        c.arm_taper = true;
        c.dot_enabled = true;
        c.dot_radius = 1.8;
        c.bdc_dots = 4;
        c.bdc_spacing = 6.5;
        items.push(CatalogItem { id: "bdc_marksman", name: "Marksman BDC", category: CatalogCategory::Bdc, cfg: c });
    }
    // 23. Cyan Rangefinder Drop
    {
        let mut c = base([20, 232, 255]);
        c.chevron_enabled = true;
        c.chevron_size = 11.0;
        c.chevron_thickness = 1.8;
        c.ring_mode = RingMode::QuadArcs;
        c.ring_radius = 27.0;
        c.ring_thickness = 1.5;
        c.ring_gap_deg = 32.0;
        c.bdc_dots = 3;
        c.bdc_spacing = 7.0;
        items.push(CatalogItem { id: "bdc_cyan_drop", name: "Cyan Drop", category: CatalogCategory::Bdc, cfg: c });
    }
    // 24. White Sniper Cross BDC
    {
        let mut c = base([250, 252, 255]);
        c.arms_mode = ArmsMode::Cross4;
        c.arm_length = 26.0;
        c.arm_gap = 4.5;
        c.arm_thickness = 1.4;
        c.dot_enabled = true;
        c.dot_radius = 1.6;
        c.bdc_dots = 4;
        c.bdc_spacing = 6.8;
        items.push(CatalogItem { id: "bdc_sniper_white", name: "Sniper Drop", category: CatalogCategory::Bdc, cfg: c });
    }

    items
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sandbox::render_sandbox_holo_mask;

    #[test]
    fn all_catalog_items_render_visible_pixels() {
        let catalog = build_catalog();
        assert_eq!(catalog.len(), 24);
        for item in &catalog {
            let mask = render_sandbox_holo_mask(&item.cfg, 128);
            let lit = mask.pixels().filter(|p| p.0[0] > 40).count();
            assert!(lit > 4, "catalog item {} rendered empty", item.id);
        }
    }
}
