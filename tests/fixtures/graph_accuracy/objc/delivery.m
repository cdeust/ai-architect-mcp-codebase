static int baseUnits(void) { return 1; }
int inventory(void) { return baseUnits(); }

@implementation Van
- (int)load { return 1; }
- (int)route:(int)zone { return zone; }
- (int)deliver { return [self load]; }
- (int)deliverTo:(int)zone { return [self route:zone]; }
@end

@implementation Bike
- (int)load { return 2; }
- (int)route:(int)zone { return zone + 1; }
@end

@implementation Depot
+ (int)load { return 3; }
- (int)load { return 4; }
+ (int)classDeliver { return [self load]; }
- (int)instanceDeliver { return [self load]; }
+ (int)classOnly { return 5; }
- (int)wrongPolarity { return [self classOnly]; }
- (int)rebound:(id)other { self = other; return [self load]; }
@end

int suppliedLoad(id carrier) { return [carrier load]; }
int suppliedRoute(id carrier, int zone) { return [carrier route:zone]; }

@interface Base
// inheritedValue is declared by its only definition below.
- (int)sharedValue;
@end
@implementation Base
- (int)inheritedValue { return 7; }
- (int)sharedValue { return 8; }
@end

@implementation Unrelated
- (int)sharedValue { return 9; }
- (int)externalValue { return 10; }
@end

@interface Middle : Base
@end
@implementation Middle
@end

@interface Child : Middle
@end
@implementation Child
- (int)readInherited { return [self inheritedValue]; }
- (int)readShared { return [self sharedValue]; }
@end

@interface ExternalChild : ExternalBase
@end
@implementation ExternalChild
- (int)unproven { return [self externalValue]; }
@end

@interface DeclaringChild : Base
- (int)sharedValue;
@end
@implementation DeclaringChild
- (int)unprovenOverride { return [self sharedValue]; }
@end
