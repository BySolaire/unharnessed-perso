// Live dictation with Apple's speech recognition. The app polls a small state:
// no callback crosses into Rust.
#import <AVFoundation/AVFoundation.h>
#import <Speech/Speech.h>

enum { IDLE, ASKING, LISTENING, FINISHING, DONE, FAILED };
static AVAudioEngine *engine;
static SFSpeechRecognizer *recognizer;
static SFSpeechAudioBufferRecognitionRequest *request;
static SFSpeechRecognitionTask *task;
static NSString *said = @"";
static int state = IDLE;
static float level = 0;
static NSUInteger run = 0;

static void release_audio(void) {
    if (engine) {
        [engine.inputNode removeTapOnBus:0];
        [engine stop];
        engine = nil;
    }
}
static void fail(NSString *why) {
    release_audio();
    [task cancel];
    task = nil;
    request = nil;
    said = why;
    state = FAILED;
}
// macOS ends a process that touches the microphone without these texts.
int dt_available(void) {
    NSBundle *b = NSBundle.mainBundle;
    return [b objectForInfoDictionaryKey:@"NSMicrophoneUsageDescription"] != nil &&
           [b objectForInfoDictionaryKey:@"NSSpeechRecognitionUsageDescription"] != nil;
}
static void hear(NSUInteger mine) {
    if (mine != run || state != ASKING) return;
    recognizer = [[SFSpeechRecognizer alloc] initWithLocale:NSLocale.currentLocale]
                     ?: [[SFSpeechRecognizer alloc] init];
    if (!recognizer.isAvailable) {
        fail(@"La reconnaissance vocale n’est pas disponible pour ta langue.");
        return;
    }
    request = [SFSpeechAudioBufferRecognitionRequest new];
    request.shouldReportPartialResults = YES;
    // Keep the voice on this Mac whenever the language allows it.
    request.requiresOnDeviceRecognition = recognizer.supportsOnDeviceRecognition;
    if (@available(macOS 13, *)) request.addsPunctuation = YES;
    engine = [AVAudioEngine new];
    AVAudioFormat *format = [engine.inputNode outputFormatForBus:0];
    if (format.sampleRate <= 0 || format.channelCount == 0) {
        fail(@"Aucun micro trouvé.");
        return;
    }
    SFSpeechAudioBufferRecognitionRequest *target = request;
    [engine.inputNode installTapOnBus:0
                           bufferSize:1024
                               format:format
                                block:^(AVAudioPCMBuffer *buffer, AVAudioTime *when) {
                                  (void)when;
                                  [target appendAudioPCMBuffer:buffer];
                                  float *samples = buffer.floatChannelData ? buffer.floatChannelData[0] : NULL;
                                  if (!samples) return;
                                  float sum = 0;
                                  for (AVAudioFrameCount i = 0; i < buffer.frameLength; i++)
                                      sum += samples[i] * samples[i];
                                  float now = sqrtf(sum / MAX(buffer.frameLength, 1u));
                                  dispatch_async(dispatch_get_main_queue(), ^{ if (mine == run) level = now; });
                                }];
    NSError *error = nil;
    [engine prepare];
    if (![engine startAndReturnError:&error]) {
        fail(error.localizedDescription ?: @"Le micro n’a pas démarré.");
        return;
    }
    state = LISTENING;
    task = [recognizer recognitionTaskWithRequest:request
                                    resultHandler:^(SFSpeechRecognitionResult *result, NSError *problem) {
                                      if (mine != run) return;
                                      if (result) said = result.bestTranscription.formattedString;
                                      if (result.isFinal || (problem && said.length)) {
                                          release_audio();
                                          state = DONE;
                                      } else if (problem) {
                                          // Silence is not an error worth a message.
                                          if (state == FINISHING || problem.code == 1110) {
                                              release_audio();
                                              state = DONE;
                                          } else {
                                              fail(problem.localizedDescription);
                                          }
                                      }
                                    }];
}
void dt_start(void) {
    if (state == LISTENING || state == ASKING || !dt_available()) return;
    NSUInteger mine = ++run;
    said = @"";
    level = 0;
    state = ASKING;
    [SFSpeechRecognizer requestAuthorization:^(SFSpeechRecognizerAuthorizationStatus status) {
      dispatch_async(dispatch_get_main_queue(), ^{
        if (mine != run) return;
        if (status != SFSpeechRecognizerAuthorizationStatusAuthorized) {
            fail(@"Autorise la reconnaissance vocale dans Réglages Système → Confidentialité.");
            return;
        }
        [AVCaptureDevice requestAccessForMediaType:AVMediaTypeAudio
                                 completionHandler:^(BOOL granted) {
                                   dispatch_async(dispatch_get_main_queue(), ^{
                                     if (mine != run) return;
                                     if (granted) hear(mine);
                                     else fail(@"Autorise le micro dans Réglages Système → Confidentialité.");
                                   });
                                 }];
      });
    }];
}
// Stop listening and wait for the last words.
void dt_finish(void) {
    if (state == ASKING) {
        run++;
        state = DONE;
    } else if (state == LISTENING) {
        state = FINISHING;
        release_audio();
        [request endAudio];
        NSUInteger mine = run;
        dispatch_after(dispatch_time(DISPATCH_TIME_NOW, 3 * NSEC_PER_SEC), dispatch_get_main_queue(), ^{
          if (mine == run && state == FINISHING) state = DONE;
        });
    }
}
void dt_cancel(void) {
    run++;
    release_audio();
    [task cancel];
    task = nil;
    request = nil;
    said = @"";
    state = IDLE;
}
int dt_poll(char *text, int size, float *volume) {
    if (![said getCString:text maxLength:(NSUInteger)size encoding:NSUTF8StringEncoding]) text[0] = 0;
    *volume = level;
    return state;
}
