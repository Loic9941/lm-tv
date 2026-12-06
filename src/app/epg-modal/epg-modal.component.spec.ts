import { ComponentFixture, TestBed } from '@angular/core/testing';
import { NgbActiveModal, NgbModalModule, NgbTooltipModule } from '@ng-bootstrap/ng-bootstrap';
import { ToastrModule } from 'ngx-toastr';

import { EpgModalComponent } from './epg-modal.component';
import { EpgModalItemComponent } from './epg-modal-item/epg-modal-item.component';
import '../testing/tauri-stub';

describe('EpgModalComponent', () => {
  let component: EpgModalComponent;
  let fixture: ComponentFixture<EpgModalComponent>;

  beforeEach(async () => {
    await TestBed.configureTestingModule({
      imports: [
        NgbTooltipModule,
        NgbModalModule,
        // MemoryService/ErrorService dépendent de ToastrService et NgbModal.
        ToastrModule.forRoot(),
      ],
      declarations: [EpgModalComponent, EpgModalItemComponent],
      providers: [NgbActiveModal],
    })
      .compileComponents();

    fixture = TestBed.createComponent(EpgModalComponent);
    component = fixture.componentInstance;
    fixture.detectChanges();
  });

  it('should create', () => {
    expect(component).toBeTruthy();
  });
});
