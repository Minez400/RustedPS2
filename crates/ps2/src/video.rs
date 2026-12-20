//! Hardware IPU MPEG1/2 & `.ps2vid`/`.pss`/`.avi` streaming video player facade (`ps2::video`).

pub use ps2_engine::video::{VideoError, VideoPlayer, VideoState};
pub use ps2_io::avi::{AviChunk, AviChunkKind, AviDemuxer, AviHeader};
pub use ps2_io::ipu::{parse_mpeg_sequence_header, MpegSeqHeader};
pub use ps2_io::pss::{
    parse_next_pss_packet, MediaError, Ps2VidChunkHeader, Ps2VidChunkKind, Ps2VidCodec,
    Ps2VidDemuxer, Ps2VidHeader, PssPacketKind, PssPesSlice, MAGIC_PS2V, PS2VID_CHUNK_HEADER_SIZE,
    PS2VID_HEADER_SIZE,
};
