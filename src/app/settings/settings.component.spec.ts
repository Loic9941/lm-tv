import { Component } from '@angular/core';
import { ComponentFixture, TestBed } from '@angular/core/testing';
import { RouterTestingModule } from '@angular/router/testing';
import { FormsModule } from '@angular/forms';
import { NgbModalModule, NgbTooltipModule } from '@ng-bootstrap/ng-bootstrap';
import { ToastrModule } from 'ngx-toastr';

import { SettingsComponent } from './settings.component';
import { SourceTileComponent } from './source-tile/source-tile.component';
import { TimeAgoPipe } from '../pipes/time-ago.pipe';
import { TimeUntilPipe } from '../pipes/time-until.pipe';
import '../testing/tauri-stub';

/** Route factice : sans source configurée, SettingsComponent redirige vers /setup. */
@Component({ template: '' })
class SetupRouteStubComponent { }

describe('SettingsComponent', () => {
  let component: SettingsComponent;
  let fixture: ComponentFixture<SettingsComponent>;

  beforeEach(async () => {
    await TestBed.configureTestingModule({
      imports: [
        RouterTestingModule.withRoutes([{ path: 'setup', component: SetupRouteStubComponent }]),
        FormsModule,
        NgbTooltipModule,
        NgbModalModule,
        // MemoryService dépend de ToastrService et NgbModal.
        ToastrModule.forRoot(),
      ],
      declarations: [
        SettingsComponent,
        SourceTileComponent,
        TimeAgoPipe,
        TimeUntilPipe,
        SetupRouteStubComponent,
      ],
    })
      .compileComponents();

    fixture = TestBed.createComponent(SettingsComponent);
    component = fixture.componentInstance;
    fixture.detectChanges();
  });

  it('should create', () => {
    expect(component).toBeTruthy();
  });
});
