// ImageIO's thumbnail path can downsample during decoding and applies EXIF
// orientation before encoding. No temporary files or helper processes.
#import <Foundation/Foundation.h>
#import <ImageIO/ImageIO.h>

CFDataRef TDCreatePreview(const uint8_t *bytes, size_t length, bool small) {
    @autoreleasepool {
        NSData *input = [NSData dataWithBytesNoCopy:(void *)bytes length:length freeWhenDone:NO];
        CGImageSourceRef source = CGImageSourceCreateWithData((__bridge CFDataRef)input, NULL);
        if (!source) return NULL;
        size_t index = CGImageSourceGetPrimaryImageIndex(source);
        NSMutableDictionary *options = [@{
            (__bridge NSString *)kCGImageSourceCreateThumbnailFromImageAlways: @YES,
            (__bridge NSString *)kCGImageSourceCreateThumbnailWithTransform: @YES,
            (__bridge NSString *)kCGImageSourceShouldCacheImmediately: @YES
        } mutableCopy];
        if (small) options[(__bridge NSString *)kCGImageSourceThumbnailMaxPixelSize] = @800;
        CGImageRef image = CGImageSourceCreateThumbnailAtIndex(
            source, index, (__bridge CFDictionaryRef)options);
        CFRelease(source);
        if (!image) return NULL;
        NSMutableData *result = [NSMutableData data];
        CGImageDestinationRef dest = CGImageDestinationCreateWithData(
            (__bridge CFMutableDataRef)result, CFSTR("public.jpeg"), 1, NULL);
        if (dest) {
            NSDictionary *settings = @{
                (__bridge NSString *)kCGImageDestinationLossyCompressionQuality: small ? @0.84 : @0.96
            };
            CGImageDestinationAddImage(dest, image, (__bridge CFDictionaryRef)settings);
        }
        CGImageRelease(image);
        if (!dest) return NULL;
        bool ok = CGImageDestinationFinalize(dest);
        CFRelease(dest);
        return ok ? (__bridge_retained CFDataRef)result : NULL;
    }
}
