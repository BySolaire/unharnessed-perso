#import <Sparkle/Sparkle.h>
static SPUStandardUpdaterController *controller;
void uh_start(void) {
    if (![NSBundle.mainBundle objectForInfoDictionaryKey:@"SUPublicEDKey"] || controller) return;
    controller = [[SPUStandardUpdaterController alloc] initWithStartingUpdater:YES updaterDelegate:nil userDriverDelegate:nil];
}
void uh_check(void) { [controller checkForUpdates:nil]; }
