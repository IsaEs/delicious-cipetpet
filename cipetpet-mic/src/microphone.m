#import <AVFoundation/AVFoundation.h>
#import <AppKit/AppKit.h>
#include <stdatomic.h>

// One engine per window. AVFoundation may call the tap on a separate thread.
static AVAudioEngine *engine;
static NSMutableData *audio;
static _Atomic float peak;
static unsigned sampleRate;
static BOOL requested;
static NSObject *gate;
static unsigned generation;

int mic_start(void) {
    AVAuthorizationStatus permission = [AVCaptureDevice authorizationStatusForMediaType:AVMediaTypeAudio];
    if (permission == AVAuthorizationStatusNotDetermined) {
        if (!requested) {
            requested = YES;
            [AVCaptureDevice requestAccessForMediaType:AVMediaTypeAudio completionHandler:^(BOOL granted){ (void)granted; }];
        }
        return 0;
    }
    if (permission != AVAuthorizationStatusAuthorized) return -1;
    if (!gate) gate = [NSObject new];
    @try {
        engine = [AVAudioEngine new];
        AVAudioInputNode *input = engine.inputNode;
        AVAudioFormat *format = [input outputFormatForBus:0];
        if (!format.channelCount || format.sampleRate < 8000 || format.sampleRate > 192000 ||
            format.commonFormat != AVAudioPCMFormatFloat32) { engine = nil; return -2; }
        sampleRate = (unsigned)llround(format.sampleRate);
        NSUInteger limit = sampleRate * 120;
        unsigned session;
        @synchronized(gate) {
            audio = [NSMutableData dataWithCapacity:limit * sizeof(float)];
            session = ++generation;
            atomic_store(&peak,0);
        }
        [input installTapOnBus:0 bufferSize:1024 format:format block:^(AVAudioPCMBuffer *buffer, AVAudioTime *time) { (void)time;
            @synchronized(gate) {
                if (session != generation || !audio || !buffer.floatChannelData) return;
                NSUInteger count = MIN((NSUInteger)buffer.frameLength,limit - audio.length / sizeof(float));
                float *p = buffer.floatChannelData[0];
                float max = 0;
                if (buffer.stride == 1) {
                    [audio appendBytes:p length:count*sizeof(float)];
                    for (NSUInteger i=0;i<count;i++) max=fmaxf(max,fabsf(p[i]));
                } else {
                    for (NSUInteger i=0;i<count;i++) {
                        float v=p[i*buffer.stride];
                        [audio appendBytes:&v length:sizeof(float)];
                        max=fmaxf(max,fabsf(v));
                    }
                }
                atomic_store(&peak,max);
            }
        }];
        NSError *error=nil;
        if ([engine startAndReturnError:&error]) return (int)sampleRate;
        [input removeTapOnBus:0];
    } @catch (NSException *ex) {}
    engine = nil;
    @synchronized(gate) { generation++; audio=nil; }
    return -2;
}

float mic_peak(void) { return atomic_load(&peak); }
void mic_stop(void) {
    @synchronized(gate) { generation++; }
    @try { [engine stop]; [engine.inputNode removeTapOnBus:0]; } @catch(NSException *ex) {}
    engine = nil;
}
size_t mic_count(void) { return audio.length / sizeof(float); }
void mic_take(float *out, size_t n) {
    if (out && n == mic_count()) [audio getBytes:out length:n*sizeof(float)];
    audio=nil;
}
void mic_settings(void) {
    [NSWorkspace.sharedWorkspace openURL:[NSURL URLWithString:@"x-apple.systempreferences:com.apple.preference.security?Privacy_Microphone"]];
}

#import <CoreAudio/CoreAudio.h>
int has_input(void) {
    AudioDeviceID device = kAudioObjectUnknown;
    UInt32 size = sizeof(device);
    AudioObjectPropertyAddress property = {kAudioHardwarePropertyDefaultInputDevice,
        kAudioObjectPropertyScopeGlobal, kAudioObjectPropertyElementMain};
    return AudioObjectGetPropertyData(kAudioObjectSystemObject,&property,0,NULL,&size,&device)==noErr
        && device != kAudioObjectUnknown;
}

// AVAudioFile decodes local WAV, M4A and other Core Audio formats in memory.
unsigned read_audio(const char *path, void *context, void (*append)(void *,const float *,size_t)) {
    @autoreleasepool {
        @try {
            NSURL *url=[NSURL fileURLWithFileSystemRepresentation:path isDirectory:NO relativeToURL:nil];
            AVAudioFile *file=[[AVAudioFile alloc] initForReading:url commonFormat:AVAudioPCMFormatFloat32 interleaved:NO error:NULL];
            AVAudioFormat *format=file.processingFormat;
            if (!file || !format.channelCount || format.sampleRate<8000 || format.sampleRate>192000) return 0;
            AVAudioPCMBuffer *b=[[AVAudioPCMBuffer alloc] initWithPCMFormat:format frameCapacity:8192];
            if (!b) return 0;
            size_t total=0;
            while ([file readIntoBuffer:b error:NULL]) {
                if (b.frameLength==0) return (unsigned)llround(format.sampleRate);
                total+=b.frameLength;
                if (total>600*format.sampleRate || total>50000000) return 0;
                float *data=b.floatChannelData[0];
                if (format.channelCount>1) {
                    for (NSUInteger i=0;i<b.frameLength;i++){
                        for (NSUInteger c=1;c<format.channelCount;c++) data[i]+=b.floatChannelData[c][i];
                        data[i]/=format.channelCount;
                    }
                }
                append(context,data,b.frameLength);
                if (b.frameLength<b.frameCapacity) return (unsigned)llround(format.sampleRate);
            }
        } @catch(NSException *ex) {}
        return 0;
    }
}

size_t mic_snapshot(float *out, size_t from, size_t max) {
    @synchronized(gate) {
        size_t count = mic_count();
        if (from >= count) return 0;
        if (!out) return count - from;
        size_t n = MIN(count - from, max);
        [audio getBytes:out range:NSMakeRange(from*sizeof(float), n*sizeof(float))];
        return n;
    }
}
