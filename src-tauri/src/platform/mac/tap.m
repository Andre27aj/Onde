// Capture du son de tout le Mac avec les taps Core Audio (macOS 14.2+).
//
// 1. Un tap global stéréo capte toutes les apps sauf Onde, et les rend muettes
//    (CATapMuted) : on n'entend plus que la version traitée.
// 2. Un périphérique agrégé privé réunit ce tap (entrée) et la vraie sortie du Mac
//    (haut-parleurs, casque…) : une seule horloge, donc ni décalage ni dérive.
// 3. À chaque cycle audio, on lit le tap, Rust applique les effets, on écrit vers
//    la vraie sortie.
// Si l'app plante, macOS détruit le tap et l'agrégé privés : le son revient tout seul.

#import <Foundation/Foundation.h>
#import <CoreAudio/CoreAudio.h>
#import <CoreAudio/AudioHardwareTapping.h>
#import <CoreAudio/CATapDescription.h>
#include <string.h>
#include <unistd.h>

typedef void (*onde_render_fn)(void *ctx, float *stereo, uint32_t frames, double sampleRate);

#define MAX_FRAMES 16384

static dispatch_queue_t gQueue;
static onde_render_fn gRender;
static void *gCtx;
static AudioObjectID gTap = kAudioObjectUnknown;
static AudioObjectID gAggregate = kAudioObjectUnknown;
static AudioObjectID gOutput = kAudioObjectUnknown;
static AudioDeviceIOProcID gProc = NULL;
static double gRate = 48000.0;
static float gScratch[MAX_FRAMES * 2];
static BOOL gWanted = NO;
static BOOL gActive = NO;
static char gOutputName[256];
static char gLastError[256];
static AudioObjectPropertyListenerBlock gDefaultListener;
static AudioObjectPropertyListenerBlock gRateListener;

static AudioObjectPropertyAddress Address(AudioObjectPropertySelector selector) {
    AudioObjectPropertyAddress a = { selector, kAudioObjectPropertyScopeGlobal, kAudioObjectPropertyElementMain };
    return a;
}

static void SetError(const char *message, OSStatus status) {
    if (status) {
        snprintf(gLastError, sizeof gLastError, "%s (code %d)", message, (int)status);
    } else {
        snprintf(gLastError, sizeof gLastError, "%s", message);
    }
}

static AudioObjectID DefaultOutput(void) {
    AudioObjectID device = kAudioObjectUnknown;
    UInt32 size = sizeof device;
    AudioObjectPropertyAddress a = Address(kAudioHardwarePropertyDefaultOutputDevice);
    AudioObjectGetPropertyData(kAudioObjectSystemObject, &a, 0, NULL, &size, &device);
    return device;
}

static NSString *StringProperty(AudioObjectID object, AudioObjectPropertySelector selector) {
    CFStringRef value = NULL;
    UInt32 size = sizeof value;
    AudioObjectPropertyAddress a = Address(selector);
    if (AudioObjectGetPropertyData(object, &a, 0, NULL, &size, &value) != noErr || value == NULL) return nil;
    return (__bridge_transfer NSString *)value;
}

// ---------------------------------------------------------------- Fil audio

static OSStatus IOProc(AudioObjectID device, const AudioTimeStamp *now,
                       const AudioBufferList *input, const AudioTimeStamp *inputTime,
                       AudioBufferList *output, const AudioTimeStamp *outputTime, void *client) {
    if (output == NULL || output->mNumberBuffers == 0) return noErr;
    for (UInt32 i = 0; i < output->mNumberBuffers; i++) {
        if (output->mBuffers[i].mData) memset(output->mBuffers[i].mData, 0, output->mBuffers[i].mDataByteSize);
    }

    AudioBuffer *out0 = &output->mBuffers[0];
    UInt32 outChannels = out0->mNumberChannels ? out0->mNumberChannels : 1;
    UInt32 frames = out0->mDataByteSize / (UInt32)(sizeof(float) * outChannels);
    if (frames > MAX_FRAMES) frames = MAX_FRAMES;
    if (frames == 0 || out0->mData == NULL) return noErr;

    // Le tap est le dernier flux d'entrée de l'agrégé (après d'éventuels micros
    // de la sortie, ex. un casque USB).
    memset(gScratch, 0, frames * 2 * sizeof(float));
    if (input && input->mNumberBuffers > 0) {
        const AudioBuffer *last = &input->mBuffers[input->mNumberBuffers - 1];
        if (last->mNumberChannels >= 2 && last->mData) {
            UInt32 ch = last->mNumberChannels;
            UInt32 n = last->mDataByteSize / (UInt32)(sizeof(float) * ch);
            if (n > frames) n = frames;
            const float *src = last->mData;
            for (UInt32 f = 0; f < n; f++) {
                gScratch[2 * f] = src[f * ch];
                gScratch[2 * f + 1] = src[f * ch + 1];
            }
        } else if (last->mNumberChannels == 1 && input->mNumberBuffers >= 2) {
            const AudioBuffer *left = &input->mBuffers[input->mNumberBuffers - 2];
            if (left->mData && last->mData) {
                UInt32 n = last->mDataByteSize / sizeof(float);
                UInt32 nl = left->mDataByteSize / sizeof(float);
                if (nl < n) n = nl;
                if (n > frames) n = frames;
                const float *l = left->mData, *r = last->mData;
                for (UInt32 f = 0; f < n; f++) {
                    gScratch[2 * f] = l[f];
                    gScratch[2 * f + 1] = r[f];
                }
            }
        }
    }

    gRender(gCtx, gScratch, frames, gRate);

    if (out0->mNumberChannels >= 2) {
        float *dst = out0->mData;
        for (UInt32 f = 0; f < frames; f++) {
            dst[f * outChannels] = gScratch[2 * f];
            dst[f * outChannels + 1] = gScratch[2 * f + 1];
        }
    } else if (output->mNumberBuffers >= 2 && output->mBuffers[1].mData) {
        float *l = out0->mData, *r = output->mBuffers[1].mData;
        UInt32 nr = output->mBuffers[1].mDataByteSize / sizeof(float);
        for (UInt32 f = 0; f < frames; f++) {
            l[f] = gScratch[2 * f];
            if (f < nr) r[f] = gScratch[2 * f + 1];
        }
    } else {
        float *dst = out0->mData;
        for (UInt32 f = 0; f < frames; f++) dst[f] = 0.5f * (gScratch[2 * f] + gScratch[2 * f + 1]);
    }
    return noErr;
}

// ---------------------------------------------------------------- Mise en place
// Tout ce qui suit tourne sur gQueue, une file série.

static void Teardown(void) {
    if (gOutput != kAudioObjectUnknown && gRateListener) {
        AudioObjectPropertyAddress a = Address(kAudioDevicePropertyNominalSampleRate);
        AudioObjectRemovePropertyListenerBlock(gOutput, &a, gQueue, gRateListener);
    }
    gRateListener = nil;
    gOutput = kAudioObjectUnknown;
    if (gAggregate != kAudioObjectUnknown) {
        if (gProc) {
            AudioDeviceStop(gAggregate, gProc);
            AudioDeviceDestroyIOProcID(gAggregate, gProc);
            gProc = NULL;
        }
        AudioHardwareDestroyAggregateDevice(gAggregate);
        gAggregate = kAudioObjectUnknown;
    }
    if (gTap != kAudioObjectUnknown) {
        AudioHardwareDestroyProcessTap(gTap);
        gTap = kAudioObjectUnknown;
    }
    gActive = NO;
}

static void Restart(void);

static BOOL Setup(void) {
    gLastError[0] = 0;
    AudioObjectID output = DefaultOutput();
    if (output == kAudioObjectUnknown) { SetError("Aucune sortie audio", 0); return NO; }
    NSString *outputUID = StringProperty(output, kAudioDevicePropertyDeviceUID);
    NSString *outputName = StringProperty(output, kAudioObjectPropertyName);
    if (outputUID == nil) { SetError("Sortie audio illisible", 0); return NO; }
    strlcpy(gOutputName, outputName.UTF8String ? outputName.UTF8String : "", sizeof gOutputName);

    // Il faut s'exclure soi-même du tap, sinon Onde capterait sa propre sortie
    // (boucle de larsen). Si macOS ne nous connaît pas, on refuse de démarrer.
    AudioObjectID me = kAudioObjectUnknown;
    pid_t pid = getpid();
    UInt32 size = sizeof me;
    AudioObjectPropertyAddress pa = Address(kAudioHardwarePropertyTranslatePIDToProcessObject);
    OSStatus status = AudioObjectGetPropertyData(kAudioObjectSystemObject, &pa, sizeof pid, &pid, &size, &me);
    if (status != noErr || me == kAudioObjectUnknown) {
        SetError("Impossible d'identifier Onde auprès de Core Audio", status);
        return NO;
    }

    CATapDescription *description = [[CATapDescription alloc] initStereoGlobalTapButExcludeProcesses:@[ @(me) ]];
    description.name = @"Onde";
    description.privateTap = YES;
    description.muteBehavior = CATapMuted;
    status = AudioHardwareCreateProcessTap(description, &gTap);
    if (status != noErr) {
        gTap = kAudioObjectUnknown;
        SetError("Capture du son refusée (Réglages Système > Confidentialité > Enregistrement audio)", status);
        return NO;
    }

    NSDictionary *aggregate = @{
        @kAudioAggregateDeviceNameKey: @"Onde",
        @kAudioAggregateDeviceUIDKey: [NSUUID UUID].UUIDString,
        @kAudioAggregateDeviceMainSubDeviceKey: outputUID,
        @kAudioAggregateDeviceIsPrivateKey: @YES,
        @kAudioAggregateDeviceIsStackedKey: @NO,
        @kAudioAggregateDeviceTapAutoStartKey: @YES,
        @kAudioAggregateDeviceSubDeviceListKey: @[ @{ @kAudioSubDeviceUIDKey: outputUID } ],
        @kAudioAggregateDeviceTapListKey: @[ @{
            @kAudioSubTapDriftCompensationKey: @YES,
            @kAudioSubTapUIDKey: description.UUID.UUIDString,
        } ],
    };
    status = AudioHardwareCreateAggregateDevice((__bridge CFDictionaryRef)aggregate, &gAggregate);
    if (status != noErr) {
        gAggregate = kAudioObjectUnknown;
        Teardown();
        SetError("Création du périphérique audio impossible", status);
        return NO;
    }

    Float64 rate = 0;
    size = sizeof rate;
    pa = Address(kAudioDevicePropertyNominalSampleRate);
    if (AudioObjectGetPropertyData(gAggregate, &pa, 0, NULL, &size, &rate) == noErr && rate > 0) gRate = rate;

    status = AudioDeviceCreateIOProcID(gAggregate, IOProc, NULL, &gProc);
    if (status == noErr) status = AudioDeviceStart(gAggregate, gProc);
    if (status != noErr) {
        Teardown();
        SetError("Démarrage audio impossible", status);
        return NO;
    }

    // Si la sortie change de fréquence (ex. AirPods qui passent en mode micro), on reconstruit.
    gOutput = output;
    gRateListener = ^(UInt32 count, const AudioObjectPropertyAddress *addresses) { Restart(); };
    AudioObjectPropertyAddress ra = Address(kAudioDevicePropertyNominalSampleRate);
    AudioObjectAddPropertyListenerBlock(gOutput, &ra, gQueue, gRateListener);

    gActive = YES;
    return YES;
}

static void Restart(void) {
    if (!gWanted) return;
    Teardown();
    Setup();
}

static void EnsureQueue(void) {
    static dispatch_once_t once;
    dispatch_once(&once, ^{
        gQueue = dispatch_queue_create("com.ajoaquim.onde.audio", DISPATCH_QUEUE_SERIAL);
    });
}

// ---------------------------------------------------------------- API pour Rust

int onde_start(onde_render_fn render, void *ctx, char *error, size_t errorLength) {
    EnsureQueue();
    __block BOOL ok = NO;
    dispatch_sync(gQueue, ^{
        if (gWanted) { ok = YES; return; }
        gRender = render;
        gCtx = ctx;
        ok = Setup();
        if (!ok) return;
        gWanted = YES;
        // Changement de sortie par défaut (casque branché, AirPods…) : on suit.
        gDefaultListener = ^(UInt32 count, const AudioObjectPropertyAddress *addresses) { Restart(); };
        AudioObjectPropertyAddress a = Address(kAudioHardwarePropertyDefaultOutputDevice);
        AudioObjectAddPropertyListenerBlock(kAudioObjectSystemObject, &a, gQueue, gDefaultListener);
    });
    if (!ok && error && errorLength) strlcpy(error, gLastError, errorLength);
    return ok ? 0 : -1;
}

void onde_stop(void) {
    EnsureQueue();
    dispatch_sync(gQueue, ^{
        if (!gWanted) return;
        gWanted = NO;
        if (gDefaultListener) {
            AudioObjectPropertyAddress a = Address(kAudioHardwarePropertyDefaultOutputDevice);
            AudioObjectRemovePropertyListenerBlock(kAudioObjectSystemObject, &a, gQueue, gDefaultListener);
            gDefaultListener = nil;
        }
        Teardown();
    });
}

int onde_is_active(void) {
    EnsureQueue();
    __block int active = 0;
    dispatch_sync(gQueue, ^{ active = gWanted && gActive; });
    return active;
}

void onde_output_name(char *buffer, size_t length) {
    EnsureQueue();
    dispatch_sync(gQueue, ^{
        AudioObjectID device = gActive ? gOutput : DefaultOutput();
        NSString *name = StringProperty(device, kAudioObjectPropertyName);
        strlcpy(buffer, name.UTF8String ? name.UTF8String : gOutputName, length);
    });
}

void onde_last_error(char *buffer, size_t length) {
    EnsureQueue();
    dispatch_sync(gQueue, ^{ strlcpy(buffer, gLastError, length); });
}
