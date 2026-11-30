// Cheat navigation has moved out of Cocoa into Platform/PauseMenu.rs.
// This adapter check verifies that it does not interpret cheat actions as OS I/O.
#import "../../Render/PauseMenu.m"
int main(void) {@autoreleasepool {
    if(ww_pause_service(40,0)||ww_pause_service(45,0))return 1;
    puts("Cocoa rejects application-owned cheat actions; run pause_menu::tests for behavior.");
}return 0;}
