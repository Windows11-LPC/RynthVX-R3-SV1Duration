#![allow(non_camel_case_types)]
#![allow(non_snake_case)]
#![allow(non_upper_case_globals)]
#![allow(clippy::missing_safety_doc)]

use std::ffi::{c_char, c_void};
use vst3::Steinberg::{FUnknown, FUnknownVtbl, TUID, uint32};
use vst3::{Interface, com_scrape_types, uid};

pub type ARAByte = u8;
pub type ARAInt32 = i32;
pub type ARAInt64 = i64;
pub type ARASize = usize;
pub type ARABool = ARAInt32;
pub type ARAUtf8Char = c_char;
pub type ARAUtf8String = *const ARAUtf8Char;
pub type ARATimePosition = f64;
pub type ARATimeDuration = f64;
pub type ARASamplePosition = ARAInt64;
pub type ARASampleCount = ARAInt64;
pub type ARAQuarterPosition = f64;
pub type ARAQuarterDuration = f64;
pub type ARASampleRate = f64;
pub type ARAChannelCount = ARAInt32;
pub type ARAPersistentID = *const c_char;
pub type ARAPitchNumber = ARAInt32;
pub type ARACircleOfFifthsIndex = ARAInt32;
pub type ARAKeySignatureIntervalUsage = ARAByte;
pub type ARAChordIntervalUsage = ARAByte;

pub const kARAFalse: ARABool = 0;
pub const kARATrue: ARABool = 1;
pub const kARAInvalidPitchNumber: ARAPitchNumber = i32::MIN;
pub const kARAInvalidFrequency: f32 = 0.0;

pub type ARAAPIGeneration = ARAInt32;
pub const kARAAPIGeneration_1_0_Draft: ARAAPIGeneration = 1;
pub const kARAAPIGeneration_1_0_Final: ARAAPIGeneration = 2;
pub const kARAAPIGeneration_2_0_Draft: ARAAPIGeneration = 3;
pub const kARAAPIGeneration_2_0_Final: ARAAPIGeneration = 4;
pub const kARAAPIGeneration_2_X_Draft: ARAAPIGeneration = 5;
pub const kARAAPIGeneration_2_3_Final: ARAAPIGeneration = 6;

pub type ARAAssertCategory = ARAInt32;
pub const kARAAssertUnspecified: ARAAssertCategory = 0;
pub const kARAAssertInvalidArgument: ARAAssertCategory = -1;
pub const kARAAssertInvalidState: ARAAssertCategory = -2;
pub const kARAAssertInvalidThread: ARAAssertCategory = -3;

pub type ARAChannelArrangementDataType = ARAInt32;
pub const kARAChannelArrangementUndefined: ARAChannelArrangementDataType = 0;
pub const kARAChannelArrangementVST3SpeakerArrangement: ARAChannelArrangementDataType = 1;

pub type ARAPlaybackTransformationFlags = ARAInt32;
pub const kARAPlaybackTransformationNoChanges: ARAPlaybackTransformationFlags = 0;
pub const kARAPlaybackTransformationTimestretch: ARAPlaybackTransformationFlags = 1 << 0;
pub const kARAPlaybackTransformationTimestretchReflectingTempo: ARAPlaybackTransformationFlags =
    1 << 1;
pub const kARAPlaybackTransformationContentBasedFadeAtTail: ARAPlaybackTransformationFlags =
    1 << 2;
pub const kARAPlaybackTransformationContentBasedFadeAtHead: ARAPlaybackTransformationFlags =
    1 << 3;
pub const kARAPlaybackTransformationContentBasedFades: ARAPlaybackTransformationFlags =
    kARAPlaybackTransformationContentBasedFadeAtHead
        | kARAPlaybackTransformationContentBasedFadeAtTail;

pub type ARAContentUpdateFlags = ARAInt32;
pub const kARAContentUpdateEverythingChanged: ARAContentUpdateFlags = 0;
pub const kARAContentUpdateSignalScopeRemainsUnchanged: ARAContentUpdateFlags = 1 << 0;
pub const kARAContentUpdateNoteScopeRemainsUnchanged: ARAContentUpdateFlags = 1 << 1;
pub const kARAContentUpdateTimingScopeRemainsUnchanged: ARAContentUpdateFlags = 1 << 2;
pub const kARAContentUpdateTuningScopeRemainsUnchanged: ARAContentUpdateFlags = 1 << 3;
pub const kARAContentUpdateHarmonicScopeRemainsUnchanged: ARAContentUpdateFlags = 1 << 4;

pub type ARAContentType = ARAInt32;
pub const kARAContentTypeNotes: ARAContentType = 10;
pub const kARAContentTypeTempoEntries: ARAContentType = 20;
pub const kARAContentTypeBarSignatures: ARAContentType = 21;
pub const kARAContentTypeStaticTuning: ARAContentType = 31;
pub const kARAContentTypeKeySignatures: ARAContentType = 42;
pub const kARAContentTypeSheetChords: ARAContentType = 45;

pub type ARAContentGrade = ARAInt32;
pub const kARAContentGradeInitial: ARAContentGrade = 0;
pub const kARAContentGradeDetected: ARAContentGrade = 1;
pub const kARAContentGradeAdjusted: ARAContentGrade = 2;
pub const kARAContentGradeApproved: ARAContentGrade = 3;

pub type ARAAnalysisProgressState = ARAInt32;
pub const kARAAnalysisProgressStarted: ARAAnalysisProgressState = 0;
pub const kARAAnalysisProgressUpdated: ARAAnalysisProgressState = 1;
pub const kARAAnalysisProgressCompleted: ARAAnalysisProgressState = 2;

pub type ARAPlugInInstanceRoleFlags = ARAInt32;
pub const kARAPlaybackRendererRole: ARAPlugInInstanceRoleFlags = 1 << 0;
pub const kARAEditorRendererRole: ARAPlugInInstanceRoleFlags = 1 << 1;
pub const kARAEditorViewRole: ARAPlugInInstanceRoleFlags = 1 << 2;

macro_rules! opaque_ref {
    ($name:ident, $impl_name:ident) => {
        pub enum $impl_name {}
        pub type $name = *mut $impl_name;
    };
}

opaque_ref!(ARADocumentControllerRef, ARADocumentControllerRefImpl);
opaque_ref!(ARAMusicalContextRef, ARAMusicalContextRefImpl);
opaque_ref!(ARAMusicalContextHostRef, ARAMusicalContextHostRefImpl);
opaque_ref!(ARARegionSequenceRef, ARARegionSequenceRefImpl);
opaque_ref!(ARARegionSequenceHostRef, ARARegionSequenceHostRefImpl);
opaque_ref!(ARAAudioSourceRef, ARAAudioSourceRefImpl);
opaque_ref!(ARAAudioSourceHostRef, ARAAudioSourceHostRefImpl);
opaque_ref!(ARAAudioModificationRef, ARAAudioModificationRefImpl);
opaque_ref!(ARAAudioModificationHostRef, ARAAudioModificationHostRefImpl);
opaque_ref!(ARAPlaybackRegionRef, ARAPlaybackRegionRefImpl);
opaque_ref!(ARAPlaybackRegionHostRef, ARAPlaybackRegionHostRefImpl);
opaque_ref!(ARAContentReaderRef, ARAContentReaderRefImpl);
opaque_ref!(ARAContentReaderHostRef, ARAContentReaderHostRefImpl);
opaque_ref!(
    ARAAudioAccessControllerHostRef,
    ARAAudioAccessControllerHostRefImpl
);
opaque_ref!(ARAAudioReaderHostRef, ARAAudioReaderHostRefImpl);
opaque_ref!(
    ARAArchivingControllerHostRef,
    ARAArchivingControllerHostRefImpl
);
opaque_ref!(ARAArchiveReaderHostRef, ARAArchiveReaderHostRefImpl);
opaque_ref!(ARAArchiveWriterHostRef, ARAArchiveWriterHostRefImpl);
opaque_ref!(
    ARAContentAccessControllerHostRef,
    ARAContentAccessControllerHostRefImpl
);
opaque_ref!(
    ARAModelUpdateControllerHostRef,
    ARAModelUpdateControllerHostRefImpl
);
opaque_ref!(
    ARAPlaybackControllerHostRef,
    ARAPlaybackControllerHostRefImpl
);
opaque_ref!(ARAPlaybackRendererRef, ARAPlaybackRendererRefImpl);
opaque_ref!(ARAEditorRendererRef, ARAEditorRendererRefImpl);
opaque_ref!(ARAEditorViewRef, ARAEditorViewRefImpl);
opaque_ref!(ARAPlugInExtensionRef, ARAPlugInExtensionRefImpl);

pub type ARAAssertFunction =
    Option<unsafe extern "C" fn(ARAAssertCategory, *const c_void, *const c_char)>;

#[cfg_attr(target_arch = "x86_64", repr(C, packed(1)))]
#[cfg_attr(not(target_arch = "x86_64"), repr(C))]
#[derive(Clone, Copy, Debug, Default)]
pub struct ARAColor {
    pub r: f32,
    pub g: f32,
    pub b: f32,
}

#[cfg_attr(target_arch = "x86_64", repr(C, packed(1)))]
#[cfg_attr(not(target_arch = "x86_64"), repr(C))]
#[derive(Clone, Copy)]
pub struct ARADocumentProperties {
    pub structSize: ARASize,
    pub name: ARAUtf8String,
}

#[cfg_attr(target_arch = "x86_64", repr(C, packed(1)))]
#[cfg_attr(not(target_arch = "x86_64"), repr(C))]
#[derive(Clone, Copy)]
pub struct ARAMusicalContextProperties {
    pub structSize: ARASize,
    pub name: ARAUtf8String,
    pub orderIndex: ARAInt32,
    pub color: *const ARAColor,
}

#[cfg_attr(target_arch = "x86_64", repr(C, packed(1)))]
#[cfg_attr(not(target_arch = "x86_64"), repr(C))]
#[derive(Clone, Copy)]
pub struct ARARegionSequenceProperties {
    pub structSize: ARASize,
    pub name: ARAUtf8String,
    pub orderIndex: ARAInt32,
    pub musicalContextRef: ARAMusicalContextRef,
    pub color: *const ARAColor,
}

#[cfg_attr(target_arch = "x86_64", repr(C, packed(1)))]
#[cfg_attr(not(target_arch = "x86_64"), repr(C))]
#[derive(Clone, Copy)]
pub struct ARAAudioSourceProperties {
    pub structSize: ARASize,
    pub name: ARAUtf8String,
    pub persistentID: ARAPersistentID,
    pub sampleCount: ARASampleCount,
    pub sampleRate: ARASampleRate,
    pub channelCount: ARAChannelCount,
    pub merits64BitSamples: ARABool,
    pub channelArrangementDataType: ARAChannelArrangementDataType,
    pub channelArrangement: *const c_void,
}

#[cfg_attr(target_arch = "x86_64", repr(C, packed(1)))]
#[cfg_attr(not(target_arch = "x86_64"), repr(C))]
#[derive(Clone, Copy)]
pub struct ARAAudioModificationProperties {
    pub structSize: ARASize,
    pub name: ARAUtf8String,
    pub persistentID: ARAPersistentID,
}

#[cfg_attr(target_arch = "x86_64", repr(C, packed(1)))]
#[cfg_attr(not(target_arch = "x86_64"), repr(C))]
#[derive(Clone, Copy)]
pub struct ARAPlaybackRegionProperties {
    pub structSize: ARASize,
    pub transformationFlags: ARAPlaybackTransformationFlags,
    pub startInModificationTime: ARATimePosition,
    pub durationInModificationTime: ARATimeDuration,
    pub startInPlaybackTime: ARATimePosition,
    pub durationInPlaybackTime: ARATimeDuration,
    pub musicalContextRef: ARAMusicalContextRef,
    pub regionSequenceRef: ARARegionSequenceRef,
    pub name: ARAUtf8String,
    pub color: *const ARAColor,
}

#[cfg_attr(target_arch = "x86_64", repr(C, packed(1)))]
#[cfg_attr(not(target_arch = "x86_64"), repr(C))]
#[derive(Clone, Copy, Default)]
pub struct ARAContentTimeRange {
    pub start: ARATimePosition,
    pub duration: ARATimeDuration,
}

#[cfg_attr(target_arch = "x86_64", repr(C, packed(1)))]
#[cfg_attr(not(target_arch = "x86_64"), repr(C))]
#[derive(Clone, Copy, Default)]
pub struct ARAContentTempoEntry {
    pub timePosition: ARATimePosition,
    pub quarterPosition: ARAQuarterPosition,
}

#[cfg_attr(target_arch = "x86_64", repr(C, packed(1)))]
#[cfg_attr(not(target_arch = "x86_64"), repr(C))]
#[derive(Clone, Copy, Default)]
pub struct ARAContentBarSignature {
    pub numerator: ARAInt32,
    pub denominator: ARAInt32,
    pub position: ARAQuarterPosition,
}

#[cfg_attr(target_arch = "x86_64", repr(C, packed(1)))]
#[cfg_attr(not(target_arch = "x86_64"), repr(C))]
#[derive(Clone, Copy)]
pub struct ARAContentNote {
    pub frequency: f32,
    pub pitchNumber: ARAPitchNumber,
    pub volume: f32,
    pub startPosition: ARATimePosition,
    pub attackDuration: ARATimeDuration,
    pub noteDuration: ARATimeDuration,
    pub signalDuration: ARATimeDuration,
}

#[cfg_attr(target_arch = "x86_64", repr(C, packed(1)))]
#[cfg_attr(not(target_arch = "x86_64"), repr(C))]
#[derive(Clone, Copy)]
pub struct ARAContentTuning {
    pub concertPitchFrequency: f32,
    pub root: ARACircleOfFifthsIndex,
    pub tunings: [f32; 12],
    pub name: ARAUtf8String,
}

#[cfg_attr(target_arch = "x86_64", repr(C, packed(1)))]
#[cfg_attr(not(target_arch = "x86_64"), repr(C))]
#[derive(Clone, Copy)]
pub struct ARAContentKeySignature {
    pub root: ARACircleOfFifthsIndex,
    pub intervals: [ARAKeySignatureIntervalUsage; 12],
    pub name: ARAUtf8String,
    pub position: ARAQuarterPosition,
}

#[cfg_attr(target_arch = "x86_64", repr(C, packed(1)))]
#[cfg_attr(not(target_arch = "x86_64"), repr(C))]
#[derive(Clone, Copy)]
pub struct ARAContentChord {
    pub root: ARACircleOfFifthsIndex,
    pub bass: ARACircleOfFifthsIndex,
    pub intervals: [ARAChordIntervalUsage; 12],
    pub name: ARAUtf8String,
    pub position: ARAQuarterPosition,
}

#[cfg_attr(target_arch = "x86_64", repr(C, packed(1)))]
#[cfg_attr(not(target_arch = "x86_64"), repr(C))]
#[derive(Clone, Copy)]
pub struct ARAAudioAccessControllerInterface {
    pub structSize: ARASize,
    pub createAudioReaderForSource: Option<
        unsafe extern "C" fn(
            ARAAudioAccessControllerHostRef,
            ARAAudioSourceHostRef,
            ARABool,
        ) -> ARAAudioReaderHostRef,
    >,
    pub readAudioSamples: Option<
        unsafe extern "C" fn(
            ARAAudioAccessControllerHostRef,
            ARAAudioReaderHostRef,
            ARASamplePosition,
            ARASampleCount,
            *const *mut c_void,
        ) -> ARABool,
    >,
    pub destroyAudioReader:
        Option<unsafe extern "C" fn(ARAAudioAccessControllerHostRef, ARAAudioReaderHostRef)>,
}

#[cfg_attr(target_arch = "x86_64", repr(C, packed(1)))]
#[cfg_attr(not(target_arch = "x86_64"), repr(C))]
#[derive(Clone, Copy)]
pub struct ARAArchivingControllerInterface {
    pub structSize: ARASize,
    pub getArchiveSize:
        Option<unsafe extern "C" fn(ARAArchivingControllerHostRef, ARAArchiveReaderHostRef) -> ARASize>,
    pub readBytesFromArchive: Option<
        unsafe extern "C" fn(
            ARAArchivingControllerHostRef,
            ARAArchiveReaderHostRef,
            ARASize,
            ARASize,
            *mut ARAByte,
        ) -> ARABool,
    >,
    pub writeBytesToArchive: Option<
        unsafe extern "C" fn(
            ARAArchivingControllerHostRef,
            ARAArchiveWriterHostRef,
            ARASize,
            ARASize,
            *const ARAByte,
        ) -> ARABool,
    >,
    pub notifyDocumentArchivingProgress:
        Option<unsafe extern "C" fn(ARAArchivingControllerHostRef, f32)>,
    pub notifyDocumentUnarchivingProgress:
        Option<unsafe extern "C" fn(ARAArchivingControllerHostRef, f32)>,
    pub getDocumentArchiveID: Option<
        unsafe extern "C" fn(ARAArchivingControllerHostRef, ARAArchiveReaderHostRef) -> ARAPersistentID,
    >,
}

#[cfg_attr(target_arch = "x86_64", repr(C, packed(1)))]
#[cfg_attr(not(target_arch = "x86_64"), repr(C))]
#[derive(Clone, Copy)]
pub struct ARAContentAccessControllerInterface {
    pub structSize: ARASize,
    pub isMusicalContextContentAvailable: Option<
        unsafe extern "C" fn(
            ARAContentAccessControllerHostRef,
            ARAMusicalContextHostRef,
            ARAContentType,
        ) -> ARABool,
    >,
    pub getMusicalContextContentGrade: Option<
        unsafe extern "C" fn(
            ARAContentAccessControllerHostRef,
            ARAMusicalContextHostRef,
            ARAContentType,
        ) -> ARAContentGrade,
    >,
    pub createMusicalContextContentReader: Option<
        unsafe extern "C" fn(
            ARAContentAccessControllerHostRef,
            ARAMusicalContextHostRef,
            ARAContentType,
            *const ARAContentTimeRange,
        ) -> ARAContentReaderHostRef,
    >,
    pub isAudioSourceContentAvailable: Option<
        unsafe extern "C" fn(
            ARAContentAccessControllerHostRef,
            ARAAudioSourceHostRef,
            ARAContentType,
        ) -> ARABool,
    >,
    pub getAudioSourceContentGrade: Option<
        unsafe extern "C" fn(
            ARAContentAccessControllerHostRef,
            ARAAudioSourceHostRef,
            ARAContentType,
        ) -> ARAContentGrade,
    >,
    pub createAudioSourceContentReader: Option<
        unsafe extern "C" fn(
            ARAContentAccessControllerHostRef,
            ARAAudioSourceHostRef,
            ARAContentType,
            *const ARAContentTimeRange,
        ) -> ARAContentReaderHostRef,
    >,
    pub getContentReaderEventCount: Option<
        unsafe extern "C" fn(ARAContentAccessControllerHostRef, ARAContentReaderHostRef) -> ARAInt32,
    >,
    pub getContentReaderDataForEvent: Option<
        unsafe extern "C" fn(
            ARAContentAccessControllerHostRef,
            ARAContentReaderHostRef,
            ARAInt32,
        ) -> *const c_void,
    >,
    pub destroyContentReader: Option<
        unsafe extern "C" fn(ARAContentAccessControllerHostRef, ARAContentReaderHostRef),
    >,
}

#[cfg_attr(target_arch = "x86_64", repr(C, packed(1)))]
#[cfg_attr(not(target_arch = "x86_64"), repr(C))]
#[derive(Clone, Copy)]
pub struct ARAModelUpdateControllerInterface {
    pub structSize: ARASize,
    pub notifyAudioSourceAnalysisProgress: Option<
        unsafe extern "C" fn(
            ARAModelUpdateControllerHostRef,
            ARAAudioSourceHostRef,
            ARAAnalysisProgressState,
            f32,
        ),
    >,
    pub notifyAudioSourceContentChanged: Option<
        unsafe extern "C" fn(
            ARAModelUpdateControllerHostRef,
            ARAAudioSourceHostRef,
            *const ARAContentTimeRange,
            ARAContentUpdateFlags,
        ),
    >,
    pub notifyAudioModificationContentChanged: Option<
        unsafe extern "C" fn(
            ARAModelUpdateControllerHostRef,
            ARAAudioModificationHostRef,
            *const ARAContentTimeRange,
            ARAContentUpdateFlags,
        ),
    >,
    pub notifyPlaybackRegionContentChanged: Option<
        unsafe extern "C" fn(
            ARAModelUpdateControllerHostRef,
            ARAPlaybackRegionHostRef,
            *const ARAContentTimeRange,
            ARAContentUpdateFlags,
        ),
    >,
    pub notifyDocumentDataChanged: Option<unsafe extern "C" fn(ARAModelUpdateControllerHostRef)>,
}

#[cfg_attr(target_arch = "x86_64", repr(C, packed(1)))]
#[cfg_attr(not(target_arch = "x86_64"), repr(C))]
#[derive(Clone, Copy)]
pub struct ARAPlaybackControllerInterface {
    pub structSize: ARASize,
    pub requestStartPlayback: Option<unsafe extern "C" fn(ARAPlaybackControllerHostRef)>,
    pub requestStopPlayback: Option<unsafe extern "C" fn(ARAPlaybackControllerHostRef)>,
    pub requestSetPlaybackPosition:
        Option<unsafe extern "C" fn(ARAPlaybackControllerHostRef, ARATimePosition)>,
    pub requestSetCycleRange:
        Option<unsafe extern "C" fn(ARAPlaybackControllerHostRef, ARATimePosition, ARATimeDuration)>,
    pub requestEnableCycle: Option<unsafe extern "C" fn(ARAPlaybackControllerHostRef, ARABool)>,
}

#[cfg_attr(target_arch = "x86_64", repr(C, packed(1)))]
#[cfg_attr(not(target_arch = "x86_64"), repr(C))]
#[derive(Clone, Copy)]
pub struct ARADocumentControllerHostInstance {
    pub structSize: ARASize,
    pub audioAccessControllerHostRef: ARAAudioAccessControllerHostRef,
    pub audioAccessControllerInterface: *const ARAAudioAccessControllerInterface,
    pub archivingControllerHostRef: ARAArchivingControllerHostRef,
    pub archivingControllerInterface: *const ARAArchivingControllerInterface,
    pub contentAccessControllerHostRef: ARAContentAccessControllerHostRef,
    pub contentAccessControllerInterface: *const ARAContentAccessControllerInterface,
    pub modelUpdateControllerHostRef: ARAModelUpdateControllerHostRef,
    pub modelUpdateControllerInterface: *const ARAModelUpdateControllerInterface,
    pub playbackControllerHostRef: ARAPlaybackControllerHostRef,
    pub playbackControllerInterface: *const ARAPlaybackControllerInterface,
}

#[cfg_attr(target_arch = "x86_64", repr(C, packed(1)))]
#[cfg_attr(not(target_arch = "x86_64"), repr(C))]
#[derive(Clone, Copy)]
pub struct ARARestoreObjectsFilter {
    pub structSize: ARASize,
    pub documentData: ARABool,
    pub audioSourceIDsCount: ARASize,
    pub audioSourceArchiveIDs: *const ARAPersistentID,
    pub audioSourceCurrentIDs: *const ARAPersistentID,
    pub audioModificationIDsCount: ARASize,
    pub audioModificationArchiveIDs: *const ARAPersistentID,
    pub audioModificationCurrentIDs: *const ARAPersistentID,
}

#[cfg_attr(target_arch = "x86_64", repr(C, packed(1)))]
#[cfg_attr(not(target_arch = "x86_64"), repr(C))]
#[derive(Clone, Copy)]
pub struct ARAStoreObjectsFilter {
    pub structSize: ARASize,
    pub documentData: ARABool,
    pub audioSourceRefsCount: ARASize,
    pub audioSourceRefs: *const ARAAudioSourceRef,
    pub audioModificationRefsCount: ARASize,
    pub audioModificationRefs: *const ARAAudioModificationRef,
}

#[cfg_attr(target_arch = "x86_64", repr(C, packed(1)))]
#[cfg_attr(not(target_arch = "x86_64"), repr(C))]
#[derive(Clone, Copy)]
pub struct ARAProcessingAlgorithmProperties {
    pub structSize: ARASize,
    pub persistentID: ARAPersistentID,
    pub name: ARAUtf8String,
}

#[cfg_attr(target_arch = "x86_64", repr(C, packed(1)))]
#[cfg_attr(not(target_arch = "x86_64"), repr(C))]
#[derive(Clone, Copy)]
pub struct ARADocumentControllerInterface {
    pub structSize: ARASize,
    pub destroyDocumentController: Option<unsafe extern "C" fn(ARADocumentControllerRef)>,
    pub getFactory: Option<unsafe extern "C" fn(ARADocumentControllerRef) -> *const ARAFactory>,
    pub beginEditing: Option<unsafe extern "C" fn(ARADocumentControllerRef)>,
    pub endEditing: Option<unsafe extern "C" fn(ARADocumentControllerRef)>,
    pub notifyModelUpdates: Option<unsafe extern "C" fn(ARADocumentControllerRef)>,
    pub beginRestoringDocumentFromArchive:
        Option<unsafe extern "C" fn(ARADocumentControllerRef, ARAArchiveReaderHostRef) -> ARABool>,
    pub endRestoringDocumentFromArchive:
        Option<unsafe extern "C" fn(ARADocumentControllerRef, ARAArchiveReaderHostRef) -> ARABool>,
    pub storeDocumentToArchive:
        Option<unsafe extern "C" fn(ARADocumentControllerRef, ARAArchiveWriterHostRef) -> ARABool>,
    pub updateDocumentProperties:
        Option<unsafe extern "C" fn(ARADocumentControllerRef, *const ARADocumentProperties)>,
    pub createMusicalContext: Option<
        unsafe extern "C" fn(
            ARADocumentControllerRef,
            ARAMusicalContextHostRef,
            *const ARAMusicalContextProperties,
        ) -> ARAMusicalContextRef,
    >,
    pub updateMusicalContextProperties: Option<
        unsafe extern "C" fn(
            ARADocumentControllerRef,
            ARAMusicalContextRef,
            *const ARAMusicalContextProperties,
        ),
    >,
    pub updateMusicalContextContent: Option<
        unsafe extern "C" fn(
            ARADocumentControllerRef,
            ARAMusicalContextRef,
            *const ARAContentTimeRange,
            ARAContentUpdateFlags,
        ),
    >,
    pub destroyMusicalContext:
        Option<unsafe extern "C" fn(ARADocumentControllerRef, ARAMusicalContextRef)>,
    pub createAudioSource: Option<
        unsafe extern "C" fn(
            ARADocumentControllerRef,
            ARAAudioSourceHostRef,
            *const ARAAudioSourceProperties,
        ) -> ARAAudioSourceRef,
    >,
    pub updateAudioSourceProperties: Option<
        unsafe extern "C" fn(
            ARADocumentControllerRef,
            ARAAudioSourceRef,
            *const ARAAudioSourceProperties,
        ),
    >,
    pub updateAudioSourceContent: Option<
        unsafe extern "C" fn(
            ARADocumentControllerRef,
            ARAAudioSourceRef,
            *const ARAContentTimeRange,
            ARAContentUpdateFlags,
        ),
    >,
    pub enableAudioSourceSamplesAccess:
        Option<unsafe extern "C" fn(ARADocumentControllerRef, ARAAudioSourceRef, ARABool)>,
    pub deactivateAudioSourceForUndoHistory:
        Option<unsafe extern "C" fn(ARADocumentControllerRef, ARAAudioSourceRef, ARABool)>,
    pub destroyAudioSource:
        Option<unsafe extern "C" fn(ARADocumentControllerRef, ARAAudioSourceRef)>,
    pub createAudioModification: Option<
        unsafe extern "C" fn(
            ARADocumentControllerRef,
            ARAAudioSourceRef,
            ARAAudioModificationHostRef,
            *const ARAAudioModificationProperties,
        ) -> ARAAudioModificationRef,
    >,
    pub cloneAudioModification: Option<
        unsafe extern "C" fn(
            ARADocumentControllerRef,
            ARAAudioModificationRef,
            ARAAudioModificationHostRef,
            *const ARAAudioModificationProperties,
        ) -> ARAAudioModificationRef,
    >,
    pub updateAudioModificationProperties: Option<
        unsafe extern "C" fn(
            ARADocumentControllerRef,
            ARAAudioModificationRef,
            *const ARAAudioModificationProperties,
        ),
    >,
    pub deactivateAudioModificationForUndoHistory:
        Option<unsafe extern "C" fn(ARADocumentControllerRef, ARAAudioModificationRef, ARABool)>,
    pub destroyAudioModification:
        Option<unsafe extern "C" fn(ARADocumentControllerRef, ARAAudioModificationRef)>,
    pub createPlaybackRegion: Option<
        unsafe extern "C" fn(
            ARADocumentControllerRef,
            ARAAudioModificationRef,
            ARAPlaybackRegionHostRef,
            *const ARAPlaybackRegionProperties,
        ) -> ARAPlaybackRegionRef,
    >,
    pub updatePlaybackRegionProperties: Option<
        unsafe extern "C" fn(
            ARADocumentControllerRef,
            ARAPlaybackRegionRef,
            *const ARAPlaybackRegionProperties,
        ),
    >,
    pub destroyPlaybackRegion:
        Option<unsafe extern "C" fn(ARADocumentControllerRef, ARAPlaybackRegionRef)>,
    pub isAudioSourceContentAvailable: Option<
        unsafe extern "C" fn(
            ARADocumentControllerRef,
            ARAAudioSourceRef,
            ARAContentType,
        ) -> ARABool,
    >,
    pub isAudioSourceContentAnalysisIncomplete: Option<
        unsafe extern "C" fn(
            ARADocumentControllerRef,
            ARAAudioSourceRef,
            ARAContentType,
        ) -> ARABool,
    >,
    pub requestAudioSourceContentAnalysis: Option<
        unsafe extern "C" fn(
            ARADocumentControllerRef,
            ARAAudioSourceRef,
            ARASize,
            *const ARAContentType,
        ),
    >,
    pub getAudioSourceContentGrade: Option<
        unsafe extern "C" fn(
            ARADocumentControllerRef,
            ARAAudioSourceRef,
            ARAContentType,
        ) -> ARAContentGrade,
    >,
    pub createAudioSourceContentReader: Option<
        unsafe extern "C" fn(
            ARADocumentControllerRef,
            ARAAudioSourceRef,
            ARAContentType,
            *const ARAContentTimeRange,
        ) -> ARAContentReaderRef,
    >,
    pub isAudioModificationContentAvailable: Option<
        unsafe extern "C" fn(
            ARADocumentControllerRef,
            ARAAudioModificationRef,
            ARAContentType,
        ) -> ARABool,
    >,
    pub getAudioModificationContentGrade: Option<
        unsafe extern "C" fn(
            ARADocumentControllerRef,
            ARAAudioModificationRef,
            ARAContentType,
        ) -> ARAContentGrade,
    >,
    pub createAudioModificationContentReader: Option<
        unsafe extern "C" fn(
            ARADocumentControllerRef,
            ARAAudioModificationRef,
            ARAContentType,
            *const ARAContentTimeRange,
        ) -> ARAContentReaderRef,
    >,
    pub isPlaybackRegionContentAvailable: Option<
        unsafe extern "C" fn(
            ARADocumentControllerRef,
            ARAPlaybackRegionRef,
            ARAContentType,
        ) -> ARABool,
    >,
    pub getPlaybackRegionContentGrade: Option<
        unsafe extern "C" fn(
            ARADocumentControllerRef,
            ARAPlaybackRegionRef,
            ARAContentType,
        ) -> ARAContentGrade,
    >,
    pub createPlaybackRegionContentReader: Option<
        unsafe extern "C" fn(
            ARADocumentControllerRef,
            ARAPlaybackRegionRef,
            ARAContentType,
            *const ARAContentTimeRange,
        ) -> ARAContentReaderRef,
    >,
    pub getContentReaderEventCount:
        Option<unsafe extern "C" fn(ARADocumentControllerRef, ARAContentReaderRef) -> ARAInt32>,
    pub getContentReaderDataForEvent: Option<
        unsafe extern "C" fn(
            ARADocumentControllerRef,
            ARAContentReaderRef,
            ARAInt32,
        ) -> *const c_void,
    >,
    pub destroyContentReader:
        Option<unsafe extern "C" fn(ARADocumentControllerRef, ARAContentReaderRef)>,
    pub createRegionSequence: Option<
        unsafe extern "C" fn(
            ARADocumentControllerRef,
            ARARegionSequenceHostRef,
            *const ARARegionSequenceProperties,
        ) -> ARARegionSequenceRef,
    >,
    pub updateRegionSequenceProperties: Option<
        unsafe extern "C" fn(
            ARADocumentControllerRef,
            ARARegionSequenceRef,
            *const ARARegionSequenceProperties,
        ),
    >,
    pub destroyRegionSequence:
        Option<unsafe extern "C" fn(ARADocumentControllerRef, ARARegionSequenceRef)>,
    pub getPlaybackRegionHeadAndTailTime: Option<
        unsafe extern "C" fn(
            ARADocumentControllerRef,
            ARAPlaybackRegionRef,
            *mut ARATimeDuration,
            *mut ARATimeDuration,
        ),
    >,
    pub restoreObjectsFromArchive: Option<
        unsafe extern "C" fn(
            ARADocumentControllerRef,
            ARAArchiveReaderHostRef,
            *const ARARestoreObjectsFilter,
        ) -> ARABool,
    >,
    pub storeObjectsToArchive: Option<
        unsafe extern "C" fn(
            ARADocumentControllerRef,
            ARAArchiveWriterHostRef,
            *const ARAStoreObjectsFilter,
        ) -> ARABool,
    >,
    pub getProcessingAlgorithmsCount:
        Option<unsafe extern "C" fn(ARADocumentControllerRef) -> ARAInt32>,
    pub getProcessingAlgorithmProperties: Option<
        unsafe extern "C" fn(
            ARADocumentControllerRef,
            ARAInt32,
        ) -> *const ARAProcessingAlgorithmProperties,
    >,
    pub getProcessingAlgorithmForAudioSource:
        Option<unsafe extern "C" fn(ARADocumentControllerRef, ARAAudioSourceRef) -> ARAInt32>,
    pub requestProcessingAlgorithmForAudioSource:
        Option<unsafe extern "C" fn(ARADocumentControllerRef, ARAAudioSourceRef, ARAInt32)>,
    pub isLicensedForCapabilities: Option<
        unsafe extern "C" fn(
            ARADocumentControllerRef,
            ARABool,
            ARASize,
            *const ARAContentType,
            ARAPlaybackTransformationFlags,
        ) -> ARABool,
    >,
    pub storeAudioSourceToAudioFileChunk: Option<
        unsafe extern "C" fn(
            ARADocumentControllerRef,
            ARAArchiveWriterHostRef,
            ARAAudioSourceRef,
            *mut ARAPersistentID,
            *mut ARABool,
        ) -> ARABool,
    >,
    pub isAudioModificationPreservingAudioSourceSignal:
        Option<unsafe extern "C" fn(ARADocumentControllerRef, ARAAudioModificationRef) -> ARABool>,
}

#[cfg_attr(target_arch = "x86_64", repr(C, packed(1)))]
#[cfg_attr(not(target_arch = "x86_64"), repr(C))]
#[derive(Clone, Copy)]
pub struct ARADocumentControllerInstance {
    pub structSize: ARASize,
    pub documentControllerRef: ARADocumentControllerRef,
    pub documentControllerInterface: *const ARADocumentControllerInterface,
}

#[cfg_attr(target_arch = "x86_64", repr(C, packed(1)))]
#[cfg_attr(not(target_arch = "x86_64"), repr(C))]
#[derive(Clone, Copy)]
pub struct ARAInterfaceConfiguration {
    pub structSize: ARASize,
    pub desiredApiGeneration: ARAAPIGeneration,
    pub assertFunctionAddress: *mut ARAAssertFunction,
}

#[cfg_attr(target_arch = "x86_64", repr(C, packed(1)))]
#[cfg_attr(not(target_arch = "x86_64"), repr(C))]
#[derive(Clone, Copy)]
pub struct ARAFactory {
    pub structSize: ARASize,
    pub lowestSupportedApiGeneration: ARAAPIGeneration,
    pub highestSupportedApiGeneration: ARAAPIGeneration,
    pub factoryID: ARAPersistentID,
    pub initializeARAWithConfiguration:
        Option<unsafe extern "C" fn(*const ARAInterfaceConfiguration)>,
    pub uninitializeARA: Option<unsafe extern "C" fn()>,
    pub plugInName: ARAUtf8String,
    pub manufacturerName: ARAUtf8String,
    pub informationURL: ARAUtf8String,
    pub version: ARAUtf8String,
    pub createDocumentControllerWithDocument: Option<
        unsafe extern "C" fn(
            *const ARADocumentControllerHostInstance,
            *const ARADocumentProperties,
        ) -> *const ARADocumentControllerInstance,
    >,
    pub documentArchiveID: ARAPersistentID,
    pub compatibleDocumentArchiveIDsCount: ARASize,
    pub compatibleDocumentArchiveIDs: *const ARAPersistentID,
    pub analyzeableContentTypesCount: ARASize,
    pub analyzeableContentTypes: *const ARAContentType,
    pub supportedPlaybackTransformationFlags: ARAPlaybackTransformationFlags,
    pub supportsStoringAudioFileChunks: ARABool,
}
unsafe impl Sync for ARAFactory {}
unsafe impl Send for ARAFactory {}

#[cfg_attr(target_arch = "x86_64", repr(C, packed(1)))]
#[cfg_attr(not(target_arch = "x86_64"), repr(C))]
#[derive(Clone, Copy)]
pub struct ARAPlaybackRendererInterface {
    pub structSize: ARASize,
    pub addPlaybackRegion:
        Option<unsafe extern "C" fn(ARAPlaybackRendererRef, ARAPlaybackRegionRef)>,
    pub removePlaybackRegion:
        Option<unsafe extern "C" fn(ARAPlaybackRendererRef, ARAPlaybackRegionRef)>,
}

#[cfg_attr(target_arch = "x86_64", repr(C, packed(1)))]
#[cfg_attr(not(target_arch = "x86_64"), repr(C))]
#[derive(Clone, Copy)]
pub struct ARAEditorRendererInterface {
    pub structSize: ARASize,
    pub addPlaybackRegion: Option<unsafe extern "C" fn(ARAEditorRendererRef, ARAPlaybackRegionRef)>,
    pub removePlaybackRegion:
        Option<unsafe extern "C" fn(ARAEditorRendererRef, ARAPlaybackRegionRef)>,
    pub addRegionSequence: Option<unsafe extern "C" fn(ARAEditorRendererRef, ARARegionSequenceRef)>,
    pub removeRegionSequence:
        Option<unsafe extern "C" fn(ARAEditorRendererRef, ARARegionSequenceRef)>,
}

#[cfg_attr(target_arch = "x86_64", repr(C, packed(1)))]
#[cfg_attr(not(target_arch = "x86_64"), repr(C))]
#[derive(Clone, Copy)]
pub struct ARAViewSelection {
    pub structSize: ARASize,
    pub playbackRegionRefsCount: ARASize,
    pub playbackRegionRefs: *const ARAPlaybackRegionRef,
    pub regionSequenceRefsCount: ARASize,
    pub regionSequenceRefs: *const ARARegionSequenceRef,
    pub timeRange: *const ARAContentTimeRange,
}

#[cfg_attr(target_arch = "x86_64", repr(C, packed(1)))]
#[cfg_attr(not(target_arch = "x86_64"), repr(C))]
#[derive(Clone, Copy)]
pub struct ARAEditorViewInterface {
    pub structSize: ARASize,
    pub notifySelection: Option<unsafe extern "C" fn(ARAEditorViewRef, *const ARAViewSelection)>,
    pub notifyHideRegionSequences:
        Option<unsafe extern "C" fn(ARAEditorViewRef, ARASize, *const ARARegionSequenceRef)>,
}

#[cfg_attr(target_arch = "x86_64", repr(C, packed(1)))]
#[cfg_attr(not(target_arch = "x86_64"), repr(C))]
#[derive(Clone, Copy)]
pub struct ARAPlugInExtensionInterface {
    pub structSize: ARASize,
    pub setPlaybackRegion:
        Option<unsafe extern "C" fn(ARAPlugInExtensionRef, ARAPlaybackRegionRef)>,
    pub removePlaybackRegion:
        Option<unsafe extern "C" fn(ARAPlugInExtensionRef, ARAPlaybackRegionRef)>,
}

#[cfg_attr(target_arch = "x86_64", repr(C, packed(1)))]
#[cfg_attr(not(target_arch = "x86_64"), repr(C))]
#[derive(Clone, Copy)]
pub struct ARAPlugInExtensionInstance {
    pub structSize: ARASize,
    pub plugInExtensionRef: ARAPlugInExtensionRef,
    pub plugInExtensionInterface: *const ARAPlugInExtensionInterface,
    pub playbackRendererRef: ARAPlaybackRendererRef,
    pub playbackRendererInterface: *const ARAPlaybackRendererInterface,
    pub editorRendererRef: ARAEditorRendererRef,
    pub editorRendererInterface: *const ARAEditorRendererInterface,
    pub editorViewRef: ARAEditorViewRef,
    pub editorViewInterface: *const ARAEditorViewInterface,
}

// ---------- ARA VST3 COM Interfaces (ARAVST3.h) ----------

pub const kARAMainFactoryClass: &str = "ARA Main Factory Class";

pub const IMainFactory_iid: TUID = uid(0xDB2A1669, 0xFAFD42A5, 0xA82F864F, 0x7B6872EA);
pub const IPlugInEntryPoint_iid: TUID = uid(0x12814E54, 0xA1CE4076, 0x82B96813, 0x16950BD6);
pub const IPlugInEntryPoint2_iid: TUID = uid(0xCD9A5913, 0xC9EB46D7, 0x96CA53AD, 0xD1DB89F5);

const fn tuid_as_guid(tuid: TUID) -> com_scrape_types::Guid {
    [
        tuid[0] as u8,
        tuid[1] as u8,
        tuid[2] as u8,
        tuid[3] as u8,
        tuid[4] as u8,
        tuid[5] as u8,
        tuid[6] as u8,
        tuid[7] as u8,
        tuid[8] as u8,
        tuid[9] as u8,
        tuid[10] as u8,
        tuid[11] as u8,
        tuid[12] as u8,
        tuid[13] as u8,
        tuid[14] as u8,
        tuid[15] as u8,
    ]
}

unsafe fn funknown_query<C, W, const OFFSET: isize>(
    this: *mut c_void,
    iid: *const TUID,
    obj: *mut *mut c_void,
) -> vst3::Steinberg::tresult
where
    C: com_scrape_types::Class,
    W: com_scrape_types::Wrapper<C>,
{
    use com_scrape_types::InterfaceList;
    unsafe {
        let header_ptr = (this as *mut u8).offset(-OFFSET) as *mut com_scrape_types::Header<C>;
        if let Some(result) = C::Interfaces::query(&*(iid as *const com_scrape_types::Guid)) {
            let ptr = W::data_from_header(header_ptr);
            W::add_ref(ptr);
            std::ptr::write_unaligned(obj, (header_ptr as *mut u8).offset(result) as *mut c_void);
            vst3::Steinberg::kResultOk
        } else {
            vst3::Steinberg::kNoInterface
        }
    }
}

unsafe fn funknown_add_ref<C, W, const OFFSET: isize>(this: *mut c_void) -> uint32
where
    C: com_scrape_types::Class,
    W: com_scrape_types::Wrapper<C>,
{
    unsafe {
        let header_ptr = (this as *mut u8).offset(-OFFSET) as *mut com_scrape_types::Header<C>;
        let ptr = W::data_from_header(header_ptr);
        W::add_ref(ptr) as uint32
    }
}

unsafe fn funknown_release<C, W, const OFFSET: isize>(this: *mut c_void) -> uint32
where
    C: com_scrape_types::Class,
    W: com_scrape_types::Wrapper<C>,
{
    unsafe {
        let header_ptr = (this as *mut u8).offset(-OFFSET) as *mut com_scrape_types::Header<C>;
        let ptr = W::data_from_header(header_ptr);
        W::release(ptr) as uint32
    }
}

const fn make_funknown_vtbl<C, W, const OFFSET: isize>() -> FUnknownVtbl
where
    C: com_scrape_types::Class,
    W: com_scrape_types::Wrapper<C>,
{
    unsafe extern "system" fn query_interface<C, W, const OFFSET: isize>(
        this: *mut FUnknown,
        iid: *const TUID,
        obj: *mut *mut c_void,
    ) -> vst3::Steinberg::tresult
    where
        C: com_scrape_types::Class,
        W: com_scrape_types::Wrapper<C>,
    {
        unsafe { funknown_query::<C, W, OFFSET>(this.cast(), iid, obj) }
    }
    unsafe extern "system" fn add_ref<C, W, const OFFSET: isize>(this: *mut FUnknown) -> uint32
    where
        C: com_scrape_types::Class,
        W: com_scrape_types::Wrapper<C>,
    {
        unsafe { funknown_add_ref::<C, W, OFFSET>(this.cast()) }
    }
    unsafe extern "system" fn release<C, W, const OFFSET: isize>(this: *mut FUnknown) -> uint32
    where
        C: com_scrape_types::Class,
        W: com_scrape_types::Wrapper<C>,
    {
        unsafe { funknown_release::<C, W, OFFSET>(this.cast()) }
    }
    FUnknownVtbl {
        queryInterface: query_interface::<C, W, OFFSET>,
        addRef: add_ref::<C, W, OFFSET>,
        release: release::<C, W, OFFSET>,
    }
}

macro_rules! ara_com_interface {
    ($name:ident, $vtbl:ident, $trait_name:ident, $iid:ident, {
        $($method:ident($($arg:ident : $ty:ty),* $(,)?) -> $ret:ty),* $(,)?
    }) => {
        #[repr(C)]
        #[derive(Copy, Clone)]
        pub struct $name {
            pub vtbl: *const $vtbl,
        }
        unsafe impl Send for $name {}
        unsafe impl Sync for $name {}
        unsafe impl com_scrape_types::Inherits<FUnknown> for $name {}
        impl com_scrape_types::Unknown for $name {
            #[inline]
            unsafe fn query_interface(
                this: *mut Self,
                iid: &com_scrape_types::Guid,
            ) -> Option<*mut c_void> {
                let ptr = this as *mut FUnknown;
                let mut obj = std::ptr::null_mut();
                if unsafe { ((*(*ptr).vtbl).queryInterface)(ptr, iid.as_ptr() as *const TUID, &mut obj) }
                    == vst3::Steinberg::kResultOk
                {
                    Some(obj)
                } else {
                    None
                }
            }
            #[inline]
            unsafe fn add_ref(this: *mut Self) -> usize {
                let ptr = this as *mut FUnknown;
                unsafe { ((*(*ptr).vtbl).addRef)(ptr) as usize }
            }
            #[inline]
            unsafe fn release(this: *mut Self) -> usize {
                let ptr = this as *mut FUnknown;
                unsafe { ((*(*ptr).vtbl).release)(ptr) as usize }
            }
        }
        unsafe impl Interface for $name {
            type Vtbl = $vtbl;
            const IID: com_scrape_types::Guid = tuid_as_guid($iid);
            #[inline]
            fn inherits(iid: &com_scrape_types::Guid) -> bool {
                iid == &Self::IID || FUnknown::inherits(iid)
            }
        }
        #[repr(C)]
        #[derive(Copy, Clone)]
        pub struct $vtbl {
            pub base: FUnknownVtbl,
            $(
                pub $method: unsafe extern "system" fn(this: *mut $name, $($arg : $ty),*) -> $ret,
            )*
        }
        pub trait $trait_name {
            $(
                unsafe fn $method(&self, $($arg : $ty),*) -> $ret;
            )*
        }
        impl<P> $trait_name for P
        where
            P: com_scrape_types::SmartPtr,
            P::Target: com_scrape_types::Inherits<$name>,
        {
            $(
                #[inline]
                unsafe fn $method(&self, $($arg : $ty),*) -> $ret {
                    let ptr = self.ptr() as *mut $name;
                    unsafe { ((*(*ptr).vtbl).$method)(ptr, $($arg),*) }
                }
            )*
        }
        impl $name {
            const fn make_vtbl<C, W, const OFFSET: isize>() -> $vtbl
            where
                C: $trait_name + com_scrape_types::Class,
                W: com_scrape_types::Wrapper<C>,
            {
                $(
                    unsafe extern "system" fn $method<C, W, const OFFSET: isize>(
                        this: *mut $name,
                        $($arg : $ty),*
                    ) -> $ret
                    where
                        C: $trait_name + com_scrape_types::Class,
                        W: com_scrape_types::Wrapper<C>,
                    {
                        unsafe {
                            let header_ptr = (this as *mut u8).offset(-OFFSET) as *mut com_scrape_types::Header<C>;
                            let ptr = <W as com_scrape_types::Wrapper<C>>::data_from_header(header_ptr);
                            (*ptr).$method($($arg),*)
                        }
                    }
                )*
                $vtbl {
                    base: make_funknown_vtbl::<C, W, OFFSET>(),
                    $($method: $method::<C, W, OFFSET>,)*
                }
            }
        }
        unsafe impl<C, W, const OFFSET: isize> com_scrape_types::Construct<C, W, OFFSET> for $name
        where
            C: $trait_name + com_scrape_types::Class,
            W: com_scrape_types::Wrapper<C>,
        {
            const OBJ: Self = $name {
                vtbl: &Self::make_vtbl::<C, W, OFFSET>(),
            };
        }
    };
}

ara_com_interface!(
    IMainFactory,
    IMainFactoryVtbl,
    IMainFactoryTrait,
    IMainFactory_iid,
    {
        getFactory() -> *const ARAFactory,
    }
);

ara_com_interface!(
    IPlugInEntryPoint,
    IPlugInEntryPointVtbl,
    IPlugInEntryPointTrait,
    IPlugInEntryPoint_iid,
    {
        getFactory() -> *const ARAFactory,
        bindToDocumentController(documentControllerRef: ARADocumentControllerRef) -> *const ARAPlugInExtensionInstance,
    }
);

ara_com_interface!(
    IPlugInEntryPoint2,
    IPlugInEntryPoint2Vtbl,
    IPlugInEntryPoint2Trait,
    IPlugInEntryPoint2_iid,
    {
        getFactory() -> *const ARAFactory,
        bindToDocumentControllerWithRoles(
            documentControllerRef: ARADocumentControllerRef,
            knownRoles: ARAPlugInInstanceRoleFlags,
            assignedRoles: ARAPlugInInstanceRoleFlags,
        ) -> *const ARAPlugInExtensionInstance,
    }
);
