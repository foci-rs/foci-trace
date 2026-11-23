from foci_trace.commissioning import (
    CommissioningCaptureBuilder,
    commissioning_report_to_json,
    format_commissioning_report,
)
from foci_trace.protocol import (
    EVENT_COMMISSION_ENGINE_START,
    EVENT_COMMISSION_ENGINE_TERMINAL,
    EVENT_COMMISSION_PHASE_END,
    EVENT_COMMISSION_PHASE_START,
    FRAME_TYPE_CONTROL_DETAIL,
    FRAME_TYPE_CRITICAL,
    FRAME_TYPE_EVENT,
    PROTOCOL_VERSION,
    SUBSYSTEM_COMMISSIONING,
    Frame,
    FrameHeader,
)

CLOCK_HZ = 1_000_000
SOURCE_KIND_FOCI = 1
SOURCE_KIND_BOARD = 0
ENGINE_COMMISSION = 1
ENGINE_CALIBRATE = 2
PHASE_ADC_CALIBRATE = 1
PHASE_INNER_DONE = 8
PHASE_CLOSED_LOOP_ACTIVATION = 10
STATUS_ACCEPTED = 0
STATUS_FAILED = 3



def _observe_event(
    builder: CommissioningCaptureBuilder,
    seq: int,
    timestamp_ticks: int,
    event_id: int,
    *,
    engine_kind: int = ENGINE_COMMISSION,
    arg2: int = 0,
    arg3: int = 0,
    level: int = 1,
) -> None:
    # Build Frame directly without decode_frame
    header = FrameHeader(
        protocol_version=PROTOCOL_VERSION,
        header_len=32,
        frame_type=FRAME_TYPE_EVENT,
        flags=0,
        payload_len=24,
        source_kind=SOURCE_KIND_BOARD,
        source_index=255,
        sequence=seq,
        timestamp_ticks=timestamp_ticks,
        boot_id=1234,
    )
    payload = {
        "level": level,
        "subsystem_id": SUBSYSTEM_COMMISSIONING,
        "event_id": event_id,
        "arg_count": 4,
        "args": [0, engine_kind, arg2, arg3],
    }
    builder.observe_event(0, header, payload)


def _observe_critical(
    builder: CommissioningCaptureBuilder,
    seq: int,
    timestamp_ticks: int,
    step_position: int,
) -> None:
    # Build minimal critical payload (observe_critical only needs non-empty dict)
    payload = {"step_position": step_position}
    builder.observe_critical(0, 0, timestamp_ticks, payload)


def _observe_control_detail(
    builder: CommissioningCaptureBuilder,
    seq: int,
    timestamp_ticks: int,
) -> None:
    # Build minimal control_detail payload (observe_control_detail only needs non-empty dict)
    payload = {"placeholder": 0}
    builder.observe_control_detail(0, 0, timestamp_ticks, payload)


def test_successful_commission_attaches_closed_loop_samples() -> None:
    builder = CommissioningCaptureBuilder()
    _observe_event(builder, 1, 1_000, EVENT_COMMISSION_ENGINE_START, arg2=1, arg3=7)
    _observe_event(
        builder, 2, 10_000, EVENT_COMMISSION_PHASE_START, arg2=PHASE_CLOSED_LOOP_ACTIVATION, arg3=3
    )
    for idx in range(60):
        _observe_critical(builder, 10 + idx, 10_000 + idx * 1_000, idx)
    for idx in range(6):
        _observe_control_detail(builder, 100 + idx, 10_000 + idx * 10_000)
    _observe_event(
        builder, 3, 80_000, EVENT_COMMISSION_PHASE_END, arg2=PHASE_CLOSED_LOOP_ACTIVATION, arg3=0
    )
    _observe_event(builder, 4, 81_000, EVENT_COMMISSION_ENGINE_TERMINAL, arg2=0, arg3=7)

    report = builder.finalize({0: CLOCK_HZ})
    text = format_commissioning_report(report)
    data = commissioning_report_to_json(report)

    assert "engine_start" in text
    assert "phase_start" in text
    assert "phase_end" in text
    assert "engine_terminal" in text
    assert "phase ClosedLoopActivation" in text
    assert "samples=60" in text
    assert "result=accepted" in text
    assert data["runs"][0]["result"] == "accepted"
    assert data["runs"][0]["phases"][0]["critical_samples"] == 60
    assert data["runs"][0]["phases"][0]["control_detail_samples"] == 6


def test_partial_capture_reports_caveat_without_crashing() -> None:
    builder = CommissioningCaptureBuilder()
    _observe_event(builder, 1, 1_000, EVENT_COMMISSION_ENGINE_START, arg2=1, arg3=4)
    _observe_event(
        builder,
        2,
        10_000,
        EVENT_COMMISSION_PHASE_START,
        arg2=PHASE_CLOSED_LOOP_ACTIVATION,
        arg3=1,
    )
    for idx in range(3):
        _observe_critical(builder, 10 + idx, 10_000 + idx * 1_000, idx)

    report = builder.finalize({0: CLOCK_HZ})
    text = format_commissioning_report(report)
    data = commissioning_report_to_json(report)

    assert "partial" in text
    assert "missing phase_end" in text
    assert data["runs"][0]["caveats"]
    assert data["runs"][0]["phases"][0]["critical_samples"] == 3


def test_back_to_back_runs_keep_their_own_phases_and_results() -> None:
    """A commission run followed by a calibrate run are reported as two runs,
    each with its own phase and the terminal result its own engine reported."""
    builder = CommissioningCaptureBuilder()
    _observe_event(builder, 1, 1_000, EVENT_COMMISSION_ENGINE_START, arg2=1, arg3=1)
    _observe_event(builder, 2, 2_000, EVENT_COMMISSION_PHASE_START, arg2=PHASE_INNER_DONE, arg3=1)
    _observe_event(
        builder, 3, 3_000, EVENT_COMMISSION_PHASE_END, arg2=PHASE_INNER_DONE, arg3=STATUS_ACCEPTED
    )
    _observe_event(
        builder, 4, 4_000, EVENT_COMMISSION_ENGINE_TERMINAL, arg2=STATUS_ACCEPTED, arg3=1
    )
    _observe_event(
        builder,
        5,
        5_000,
        EVENT_COMMISSION_ENGINE_START,
        engine_kind=ENGINE_CALIBRATE,
        arg2=1,
        arg3=2,
    )
    _observe_event(
        builder,
        6,
        6_000,
        EVENT_COMMISSION_PHASE_START,
        engine_kind=ENGINE_CALIBRATE,
        arg2=PHASE_ADC_CALIBRATE,
        arg3=1,
    )
    _observe_event(
        builder,
        7,
        7_000,
        EVENT_COMMISSION_PHASE_END,
        engine_kind=ENGINE_CALIBRATE,
        arg2=PHASE_ADC_CALIBRATE,
        arg3=STATUS_FAILED,
    )
    _observe_event(
        builder,
        8,
        8_000,
        EVENT_COMMISSION_ENGINE_TERMINAL,
        engine_kind=ENGINE_CALIBRATE,
        arg2=STATUS_FAILED,
        arg3=2,
    )

    report = builder.finalize({0: CLOCK_HZ})
    data = commissioning_report_to_json(report)

    assert [run["engine_kind"] for run in data["runs"]] == ["commission", "calibrate"]
    assert [run["engine_seq"] for run in data["runs"]] == [1, 2]
    assert [[phase["phase_id"] for phase in run["phases"]] for run in data["runs"]] == [
        [PHASE_INNER_DONE],
        [PHASE_ADC_CALIBRATE],
    ]
    assert [run["result_code"] for run in data["runs"]] == [STATUS_ACCEPTED, STATUS_FAILED]
    assert [run["terminal_ticks"] for run in data["runs"]] == [4_000, 8_000]
    assert not report.caveats
    assert all(not run["caveats"] for run in data["runs"])
