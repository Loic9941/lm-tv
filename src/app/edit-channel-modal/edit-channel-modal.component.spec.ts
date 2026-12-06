import { ComponentFixture, TestBed } from '@angular/core/testing';
import { FormsModule } from '@angular/forms';
import { NgbActiveModal, NgbModalModule, NgbTypeaheadModule } from '@ng-bootstrap/ng-bootstrap';
import { ToastrModule } from 'ngx-toastr';

import { EditChannelModalComponent } from './edit-channel-modal.component';
import '../testing/tauri-stub';

describe('EditChannelModalComponent', () => {
  let component: EditChannelModalComponent;
  let fixture: ComponentFixture<EditChannelModalComponent>;

  beforeEach(async () => {
    await TestBed.configureTestingModule({
      imports: [
        FormsModule,
        NgbTypeaheadModule,
        NgbModalModule,
        // MemoryService/ErrorService dépendent de ToastrService et NgbModal.
        ToastrModule.forRoot(),
      ],
      declarations: [EditChannelModalComponent],
      providers: [NgbActiveModal],
    })
      .compileComponents();

    fixture = TestBed.createComponent(EditChannelModalComponent);
    component = fixture.componentInstance;
    fixture.detectChanges();
  });

  it('should create', () => {
    expect(component).toBeTruthy();
  });
});
