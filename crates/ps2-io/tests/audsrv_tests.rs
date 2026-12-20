use core::mem::size_of;
use ps2_io::audsrv::{
    encode_adpcm_load_args, pan_and_volume_gains, volume_to_spu2_gain, AudsrvAdpcm, AudsrvFmt,
    AudsrvFn, AUDSRV_IRX_ID,
};

#[test]
fn audsrv_opcodes_server_id_and_gain_lut_match_ps2sdk() {
    assert_eq!(AUDSRV_IRX_ID, 0x0870_884E);
    assert_eq!(AudsrvFn::Init as i32, 0x0000);
    assert_eq!(AudsrvFn::Quit as i32, 0x0001);
    assert_eq!(AudsrvFn::FormatOk as i32, 0x0002);
    assert_eq!(AudsrvFn::SetFormat as i32, 0x0003);
    assert_eq!(AudsrvFn::PlayAudio as i32, 0x0004);
    assert_eq!(AudsrvFn::WaitAudio as i32, 0x0005);
    assert_eq!(AudsrvFn::StopAudio as i32, 0x0006);
    assert_eq!(AudsrvFn::SetVolume as i32, 0x0007);
    assert_eq!(AudsrvFn::InitAdpcm as i32, 0x0016);
    assert_eq!(AudsrvFn::LoadAdpcm as i32, 0x0017);
    assert_eq!(AudsrvFn::PlayAdpcm as i32, 0x0018);
    assert_eq!(AudsrvFn::AdpcmSetVolume as i32, 0x0019);
    assert_eq!(AudsrvFn::Available as i32, 0x001A);
    assert_eq!(AudsrvFn::Queued as i32, 0x001B);
    assert_eq!(AudsrvFn::FreeAdpcm as i32, 0x001C);
    assert_eq!(AudsrvFn::IsAdpcmPlaying as i32, 0x001D);

    assert_eq!(size_of::<AudsrvFmt>(), 12);
    assert_eq!(size_of::<AudsrvAdpcm>(), 20);

    assert_eq!(volume_to_spu2_gain(0), 0x0000);
    assert_eq!(volume_to_spu2_gain(100), 0x3FFF);
    assert_eq!(pan_and_volume_gains(100, -100), (0x3FFF, 0x0000));
    assert_eq!(pan_and_volume_gains(100, 100), (0x0000, 0x3FFF));
    assert_eq!(pan_and_volume_gains(100, 0), (0x3FFF, 0x3FFF));

    let args = encode_adpcm_load_args(0x0012_3400, 4096, 7);
    assert_eq!(args, [0x0012_3400, 4096, 7]);
}
