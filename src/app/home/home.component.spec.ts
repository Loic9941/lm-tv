import { Component } from '@angular/core';
import { ComponentFixture, TestBed } from '@angular/core/testing';
import { FormsModule } from '@angular/forms';
import { RouterTestingModule } from '@angular/router/testing';
import { NoopAnimationsModule } from '@angular/platform-browser/animations';
import { NgbModalModule, NgbTooltipModule } from '@ng-bootstrap/ng-bootstrap';
import { MatMenuModule } from '@angular/material/menu';
import { KeyboardShortcutsModule } from 'ng-keyboard-shortcuts';
import { ToastrModule } from 'ngx-toastr';

import { HomeComponent } from './home.component';
import { HeroBannerComponent } from './hero-banner/hero-banner.component';
import { ChannelRowComponent } from './channel-row/channel-row.component';
import { ChannelTileComponent } from '../channel-tile/channel-tile.component';
import { SortButtonComponent } from './sort-button/sort-button.component';
import { SortItemComponent } from './sort-button/sort-item/sort-item.component';
import '../testing/tauri-stub';

/** Route factice : sans source configurée, HomeComponent redirige vers /setup. */
@Component({ template: '' })
class SetupRouteStubComponent { }

describe('HomeComponent', () => {
  let component: HomeComponent;
  let fixture: ComponentFixture<HomeComponent>;

  beforeEach(async () => {
    await TestBed.configureTestingModule({
      imports: [
        RouterTestingModule.withRoutes([{ path: 'setup', component: SetupRouteStubComponent }]),
        FormsModule,
        NoopAnimationsModule,
        NgbModalModule,
        NgbTooltipModule,
        MatMenuModule,
        KeyboardShortcutsModule.forRoot(),
        ToastrModule.forRoot(),
      ],
      declarations: [
        HomeComponent,
        HeroBannerComponent,
        ChannelRowComponent,
        ChannelTileComponent,
        SortButtonComponent,
        SortItemComponent,
        SetupRouteStubComponent,
      ],
    })
      .compileComponents();

    fixture = TestBed.createComponent(HomeComponent);
    component = fixture.componentInstance;
    fixture.detectChanges();
  });

  it('should create', () => {
    expect(component).toBeTruthy();
  });

  it('should render the topbar with the five view tabs and the search input', () => {
    const compiled = fixture.nativeElement as HTMLElement;
    expect(compiled.querySelectorAll('[id^="viewMode-"]').length).toBe(5);
    expect(compiled.querySelector('#search')).toBeTruthy();
  });
});
