use ps2_engine::panic_screen::{format_panic_report, PanicReportLines};
use ps2_hal::panic_ctx::{PanicKind, PanicSnapshot};

fn join_report(rep: &PanicReportLines) -> String {
    (0..rep.count)
        .map(|i| rep.line_str(i))
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn panic_screen_formats_rust_panic_cpu_exception_and_dmac_buserr_reports() {
    // 1. Rust panic with message and location
    let mut rp = PanicSnapshot::empty();
    rp.kind = PanicKind::RustPanic;
    rp.set_file("examples/hello-ps2/src/main.rs");
    rp.line = 77;
    rp.col = 5;
    rp.set_msg("index out of bounds: the len is 4 but the index is 9");
    rp.gprs[29] = 0x01FF_FE00; // $sp
    rp.gprs[31] = 0x0010_4210; // $ra
    let rep = format_panic_report(&rp);
    let joined = join_report(&rep);
    assert!(joined.contains("RUST PANIC"));
    assert!(joined.contains("examples/hello-ps2/src/main.rs:77:5"));
    assert!(joined.contains("index out of bounds"));
    assert!(joined.contains("00104210"));

    // 2. EE CPU exception with EPC + BadVAddr
    let mut ce = PanicSnapshot::empty();
    ce.kind = PanicKind::CpuException;
    ce.exc_code = 4;
    ce.epc = 0x0011_2234;
    ce.badvaddr = 0xDEAD_BEEF;
    let rep_ce = format_panic_report(&ce);
    let j_ce = join_report(&rep_ce);
    assert!(j_ce.contains("EE CPU EXCEPTION"));
    assert!(j_ce.contains("ADDRESS ERROR (LOAD)"));
    assert!(j_ce.contains("00112234") && j_ce.contains("DEADBEEF"));

    // 3. DMAC Bus Error (the exact ps2-browser crash class!)
    let mut db = PanicSnapshot::empty();
    db.kind = PanicKind::DmacBusError;
    db.d_stat = 0x0000_8020;
    db.fault_ch_idx = 5;
    db.fault_ch_madr = 0x1A55_5760;
    let rep_db = format_panic_report(&db);
    let j_db = join_report(&rep_db);
    assert!(j_db.contains("DMAC BUS ERROR"));
    assert!(j_db.contains("SIF0 (IOP->EE)"));
    assert!(j_db.contains("1A555760"));
}

#[test]
fn panic_screen_setup_disables_z_writes_enables_colclamp_and_formats_in_place() {
    use ps2_engine::panic_screen::{
        format_panic_report_into, panic_screen_setup_regs, PanicReportLines,
    };
    use ps2_hal::gs_regs::GsReg;

    // In-place formatter avoids placing a 2 KB return value on PANIC_STACK and preserves newlines
    let mut snap = PanicSnapshot::empty();
    snap.kind = PanicKind::RustPanic;
    snap.set_msg("assertion failed:\n  left: 1\n right: 2");
    let mut out = PanicReportLines::empty();
    format_panic_report_into(&snap, &mut out);
    let lines: Vec<&str> = (0..out.count).map(|i| out.line_str(i)).collect();
    assert!(lines.iter().any(|l| l.contains("assertion failed:")));
    assert!(lines.iter().any(|l| l.contains("left: 1")));
    assert!(lines.iter().any(|l| l.contains("right: 2")));

    // GS setup registers MUST mask Z-buffer writes (`ZMSK=1`, bit 32) and enable `COLCLAMP=1`
    let regs = panic_screen_setup_regs(0);
    let zbuf = regs
        .iter()
        .find(|&&(r, _)| r == GsReg::Zbuf1)
        .map(|&(_, v)| v)
        .expect("Zbuf1 must be configured");
    assert_ne!(zbuf & (1u64 << 32), 0, "Zbuf1 ZMSK bit 32 must be set to protect FBP=0");
    let colclamp = regs
        .iter()
        .find(|&&(r, _)| r == GsReg::Colclamp)
        .map(|&(_, v)| v)
        .expect("Colclamp must be configured");
    assert_eq!(colclamp, 1);
}
