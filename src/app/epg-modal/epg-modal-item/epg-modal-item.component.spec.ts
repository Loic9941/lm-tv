import { ComponentFixture, TestBed } from '@angular/core/testing';
import { NgbModalModule, NgbTooltipModule } from '@ng-bootstrap/ng-bootstrap';
import { ToastrModule } from 'ngx-toastr';

import { EpgModalItemComponent } from './epg-modal-item.component';
import { EPG } from '../../models/epg';
import '../../testing/tauri-stub';

describe('EpgModalItemComponent', () => {
  let component: EpgModalItemComponent;
  let fixture: ComponentFixture<EpgModalItemComponent>;

  beforeEach(async () => {
    await TestBed.configureTestingModule({
      imports: [
        NgbTooltipModule,
        NgbModalModule,
        // MemoryService/ErrorService/DownloadService dépendent de ToastrService et NgbModal.
        ToastrModule.forRoot(),
      ],
      declarations: [EpgModalItemComponent],
    })
      .compileComponents();

    fixture = TestBed.createComponent(EpgModalItemComponent);
    component = fixture.componentInstance;
    // notificationOn() consulte epg.epg_id : un programme minimal est nécessaire au rendu.
    component.epg = {
      epg_id: 'epg-1',
      title: 'Programme de test',
      description: '',
      start_time: '00:00',
      start_timestamp: 0,
      end_time: '01:00',
      has_archive: false,
      now_playing: false,
    };
    fixture.detectChanges();
  });

  it('should create', () => {
    expect(component).toBeTruthy();
  });
});
