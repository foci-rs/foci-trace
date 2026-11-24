//! Verify the generated vocabulary matches expected Python table values.

use foci_trace_proto::vocabulary_generated::*;

#[test]
fn phase_names_match_python_tables() {
    // Hand-picked from the Python _vocabulary_generated.py at fbc8ee5 PHASE_NAMES
    assert_eq!(phase_name(1), Some("AdcCalibrate"));
    assert_eq!(phase_name(5), Some("ElectricalIdentification"));
    assert_eq!(phase_name(11), Some("GainFloorMeasurement"));
    assert_eq!(phase_name(0), None);
    assert_eq!(phase_name(255), None);
}

#[test]
fn commission_error_names_match_python_tables() {
    // Hand-picked from the Python _vocabulary_generated.py at fbc8ee5 COMMISSION_ERROR_NAMES
    assert_eq!(commission_error_name(1), Some("motor_enabled"));
    assert_eq!(commission_error_name(14), Some("shutdown"));
    assert_eq!(commission_error_name(74), Some("cancelled"));
    assert_eq!(commission_error_name(0), None);
    assert_eq!(commission_error_name(255), None);
}

#[test]
fn level_names_match_python_tables() {
    // From the Python _vocabulary_generated.py at fbc8ee5 LEVEL_NAMES
    assert_eq!(level_name(1), Some("info"));
    assert_eq!(level_name(2), Some("warn"));
    assert_eq!(level_name(3), Some("error"));
    assert_eq!(level_name(0), None);
    assert_eq!(level_name(255), None);
}

#[test]
fn subsystem_names_match_python_tables() {
    // From the Python _vocabulary_generated.py at fbc8ee5 SUBSYSTEM_NAMES
    assert_eq!(subsystem_name(1), Some("tmc_control"));
    assert_eq!(subsystem_name(6), Some("safety_shutdown"));
    assert_eq!(subsystem_name(7), Some("commissioning"));
    assert_eq!(subsystem_name(0), None);
    assert_eq!(subsystem_name(255), None);
}

#[test]
fn commissioning_event_names_match_python_tables() {
    // From the Python _vocabulary_generated.py at fbc8ee5 COMMISSIONING_EVENT_NAMES
    assert_eq!(
        commissioning_event_name(100),
        Some("commission_engine_start")
    );
    assert_eq!(commissioning_event_name(102), Some("commission_phase_end"));
    assert_eq!(
        commissioning_event_name(103),
        Some("commission_engine_terminal")
    );
    assert_eq!(commissioning_event_name(0), None);
    assert_eq!(commissioning_event_name(65535), None);
}

#[test]
fn subsystem_constants_match_python() {
    // From the Python _vocabulary_generated.py at fbc8ee5
    assert_eq!(SUBSYSTEM_TMC_CONTROL, 1);
    assert_eq!(SUBSYSTEM_STEP_TIMER, 2);
    assert_eq!(SUBSYSTEM_USB_TRACE, 3);
    assert_eq!(SUBSYSTEM_SAFETY_SHUTDOWN, 6);
    assert_eq!(SUBSYSTEM_COMMISSIONING, 7);
}

#[test]
fn event_constants_match_python() {
    // From the Python _vocabulary_generated.py at fbc8ee5
    assert_eq!(EVENT_SPI_SAMPLE_DURATION, 11);
    assert_eq!(EVENT_PHASE_BOUNDARY, 12);
    assert_eq!(EVENT_COMMISSION_ENGINE_START, 100);
    assert_eq!(EVENT_COMMISSION_PHASE_START, 101);
    assert_eq!(EVENT_COMMISSION_PHASE_END, 102);
    assert_eq!(EVENT_COMMISSION_ENGINE_TERMINAL, 103);
}
