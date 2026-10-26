import struct

from foci_trace.protocol import FRAME_TYPE_VELOCITY_SWEEP_EVIDENCE, PROTOCOL_VERSION, decode_frame
from foci_trace.velocity_integral import derive_integral_ladder, integral_plan_digest


def _framed(payload: bytes) -> bytes:
    header = struct.pack(
        "<IBBBBHBBIQII",
        0x43525446,
        PROTOCOL_VERSION,
        32,
        FRAME_TYPE_VELOCITY_SWEEP_EVIDENCE,
        0,
        len(payload),
        1,
        0,
        1,
        123,
        456,
        0,
    )
    return header + payload


_SCHEMA_19_CORE_FIXTURE = bytes.fromhex(
    "00090000000000efa2d9826dc26fec001f008048f4c8130000402e305b67a3"
    "f07700020000000000000000000000000000000000000090120b00d1d00b00"
    "2f2ff4ff70edf4ff2a11000008010000a8610000a00f00000d3c000f780000"
    "0be609001e05c05d0000f82a0000"
)
_SCHEMA_19_SCHEDULE_FIXTURE = bytes.fromhex(
    "00090000000000efa2d9826dc26fec010d0100020003000400080010002000"
    "4000800000010002d402000400d0070020a10700e0990300a7c00200f80503"
    "000a1a00001027000001c4090000fa000000711b0000711b0000b80b"
)
_SCHEMA_19_RECOVERY_FIXTURE = bytes.fromhex(
    "00090000000000efa2d9826dc26fec02e80300007eb91b00c0c62d000f00"
)


def test_schema_nineteen_firmware_encoding_replays_the_ramp_into_the_digest() -> None:
    core, schedule, recovery = (
        decode_frame(_framed(fixture)).payload
        for fixture in (
            _SCHEMA_19_CORE_FIXTURE,
            _SCHEMA_19_SCHEDULE_FIXTURE,
            _SCHEMA_19_RECOVERY_FIXTURE,
        )
    )

    assert core["schema_revision"] == 19
    assert core["i_top_cap"] == 1_310
    assert core["ramp_milli_rpm_per_ms"] == 24_000
    assert core["ramp_us"] == 11_000
    assert core["plan_digest"] == 0xEC6FC26D82D9A2EF

    plan = {**core, **schedule, **recovery}
    ladder = derive_integral_ladder(
        pwm_hz=plan["pwm_hz"],
        moving_stroke_us=plan["moving_stroke_us"],
        shortest_suffix_us=64_000,
        maximum_i=8_192,
        schema_revision=19,
        build_features=plan["build_features"],
    )
    assert ladder["positive_i"] == plan["positive_i"]
    assert integral_plan_digest(plan) == core["plan_digest"]
